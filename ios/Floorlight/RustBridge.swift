// The bridge to the Rust core (crates/mobile, header Bridge/floorlight.h; ADR 0071).
// Every fl_app_* call happens on the main thread. Rust calls back through C function
// pointers; `ctx` is this object, unretained (the bridge lives as long as the app).
// A callback never calls back into Rust synchronously: UIKit work that may (the
// keyboard, presenting sheets) is dispatched to the next main-queue turn.

import AVFoundation
import Foundation
import RoomPlan
import SwiftUI
import UIKit

enum ScanKind: UInt32 {
    case pairingQR = 0  // FL_SCAN_PAIRING_QR
    case room = 1  // FL_SCAN_ROOM
}

@MainActor
final class RustBridge: ObservableObject {
    let metalView = MetalView(frame: .zero)
    @Published var showQRScanner = false
    @Published var showRoomCapture = false
    /// Without LiDAR, "Import" picks a RoomPlan export file instead (owner decision E11).
    @Published var showRoomFilePicker = false

    private var app: OpaquePointer?
    private var timer: Timer?

    init() {
        metalView.bridge = self
        app = fl_app_new(Self.configJSON(), callbacks())
        if app == nil {
            NSLog("floorlight: the Rust core did not start (see the log above)")
        }
        let nc = NotificationCenter.default
        nc.addObserver(forName: UIResponder.keyboardWillChangeFrameNotification, object: nil, queue: .main) { [weak self] note in
            MainActor.assumeIsolated { self?.keyboardChanged(note) }
        }
        nc.addObserver(forName: UIResponder.keyboardWillHideNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.setKeyboardInset(0) }
        }
        let hasCamera = AVCaptureDevice.default(for: .video) != nil
        if let app { fl_app_set_can_scan(app, hasCamera) }
        reschedule()
    }

    deinit {
        if let app { fl_app_free(app) }
    }

    // MARK: start configuration

    private static func configJSON() -> String {
        let fm = FileManager.default
        let dir = (try? fm.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true))
            ?? fm.temporaryDirectory
        var cfg: [String: Any] = [
            "data_dir": dir.path,
            "locale": Locale.preferredLanguages.first ?? "en",
            "device_name": UIDevice.current.name,
            // `-demo YES` as a launch argument (Xcode scheme, simctl launch) starts the demo
            "demo": UserDefaults.standard.bool(forKey: "demo"),
            "utc_offset_s": TimeZone.current.secondsFromGMT(),
        ]
        #if DEBUG
        // `-resetCredentials YES` (debug builds): start over with the first run
        if UserDefaults.standard.bool(forKey: "resetCredentials") { KeychainStore.delete() }
        #endif
        // the Keychain keeps {"hub": …, "remote": …} (crates/mobile/src/config.rs)
        if let json = KeychainStore.load(),
           let data = json.data(using: .utf8),
           let stored = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            for key in ["hub", "remote"] {
                if let v = stored[key] { cfg[key] = v }
            }
        }
        let data = (try? JSONSerialization.data(withJSONObject: cfg)) ?? Data("{}".utf8)
        return String(data: data, encoding: .utf8) ?? "{}"
    }

    // MARK: callbacks from Rust

    private func callbacks() -> FlCallbacks {
        let ctx = Unmanaged.passUnretained(self).toOpaque()
        return FlCallbacks(
            ctx: ctx,
            request_redraw: { ctx in
                MainActor.assumeIsolated { RustBridge.from(ctx).metalView.requestFrame() }
            },
            wake: { ctx in
                // any thread: hop to the main thread; the block keeps the bridge alive
                let bridge = RustBridge.from(ctx)
                DispatchQueue.main.async { bridge.wake() }
            },
            set_keyboard: { ctx, mode in
                // becomeFirstResponder posts keyboard notifications synchronously, whose
                // observers call into Rust: never do that inside this Rust call (review I2)
                let bridge = RustBridge.from(ctx)
                DispatchQueue.main.async { bridge.metalView.setKeyboard(mode: mode) }
            },
            save_credentials: { ctx, json in
                if let json { KeychainStore.save(String(cString: json)) } else { KeychainStore.delete() }
            },
            open_url: { ctx, url in
                guard let url, let u = URL(string: String(cString: url)) else { return }
                MainActor.assumeIsolated { UIApplication.shared.open(u) }
            },
            copy_text: { ctx, text in
                if let text { UIPasteboard.general.string = String(cString: text) }
            },
            request_scan: { ctx, kind in
                MainActor.assumeIsolated {
                    let bridge = RustBridge.from(ctx)
                    switch ScanKind(rawValue: kind) {
                    case .pairingQR: bridge.showQRScanner = true
                    case .room:
                        if RoomCaptureSession.isSupported {
                            bridge.showRoomCapture = true
                        } else {
                            // no LiDAR: import a RoomPlan export (JSON) from Files instead
                            // (owner decision E11); presenting it waits for the next turn
                            DispatchQueue.main.async { bridge.showRoomFilePicker = true }
                        }
                    case nil: break
                    }
                }
            }
        )
    }

    nonisolated private static func from(_ ctx: UnsafeMutableRawPointer?) -> RustBridge {
        Unmanaged<RustBridge>.fromOpaque(ctx!).takeUnretainedValue()
    }

    // MARK: calls into Rust

    func attach(layer: CAMetalLayer, width: UInt32, height: UInt32, scale: Double) {
        guard let app else { return }
        fl_app_attach_layer(app, Unmanaged.passUnretained(layer).toOpaque(), width, height, scale)
        reschedule()
    }

    func resize(width: UInt32, height: UInt32, scale: Double) {
        guard let app else { return }
        fl_app_resize(app, width, height, scale)
    }

    func setInsets(_ i: UIEdgeInsets) {
        guard let app else { return }
        fl_app_set_insets(app, Float(i.top), Float(i.right), Float(i.bottom), Float(i.left))
    }

    private func keyboardChanged(_ note: Notification) {
        guard let end = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect,
              let window = metalView.window else { return }
        let frame = metalView.convert(end, from: window.screen.coordinateSpace)
        setKeyboardInset(max(0, metalView.bounds.maxY - frame.minY))
    }

    private func setKeyboardInset(_ points: CGFloat) {
        guard let app else { return }
        fl_app_set_keyboard_inset(app, Float(points))
    }

    func frame() -> Bool {
        guard let app else { return false }
        let more = fl_app_frame(app)
        reschedule()
        return more
    }

    func touch(id: UInt64, phase: UInt32, x: Float, y: Float) {
        guard let app else { return }
        fl_app_touch(app, id, phase, x, y)
        reschedule()
    }

    func text(_ s: String) {
        guard let app else { return }
        fl_app_text(app, s)
    }

    func key(_ k: UInt32) {
        guard let app else { return }
        fl_app_key(app, k)
    }

    func wake() {
        guard let app else { return }
        fl_app_wake(app)
        reschedule()
    }

    func setPhase(_ phase: ScenePhase) {
        guard let app else { return }
        let raw: UInt32
        switch phase {
        case .active: raw = UInt32(FL_PHASE_ACTIVE)
        case .inactive: raw = UInt32(FL_PHASE_INACTIVE)
        case .background: raw = UInt32(FL_PHASE_BACKGROUND)
        @unknown default: raw = UInt32(FL_PHASE_INACTIVE)
        }
        fl_app_set_phase(app, raw)
        reschedule()
    }

    func openURL(_ url: URL) {
        guard let app else { return }
        _ = fl_app_open_url(app, url.absoluteString)
        reschedule()
    }

    /// The user closed a scanner without a result.
    func scanCancelled(_ kind: ScanKind) {
        scanned(kind, payload: Data())
    }

    /// A scanner failed; Rust shows `message` (the import flow, or the first run).
    func scanFailed(_ kind: ScanKind, message: String) {
        showQRScanner = false
        showRoomCapture = false
        showRoomFilePicker = false
        guard let app else { return }
        fl_app_scan_failed(app, kind.rawValue, message)
        reschedule()
    }

    /// A RoomPlan export picked in Files (no LiDAR, owner decision E11) goes to Rust like
    /// a scan; a file that cannot be read ends the import with a message.
    func roomFilePicked(_ url: URL) {
        showRoomFilePicker = false
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        // the importer reads at most 16 MiB of JSON (crates/house/src/import/roomplan.rs)
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        guard size <= 16 << 20, let data = try? Data(contentsOf: url) else {
            scanFailed(.room, message: "This file cannot be read as a RoomPlan export.")
            return
        }
        scanned(.room, payload: data)
    }

    func scanned(_ kind: ScanKind, payload: Data) {
        showQRScanner = false
        showRoomCapture = false
        showRoomFilePicker = false
        guard let app else { return }
        payload.withUnsafeBytes { buf in
            fl_app_scanned(app, kind.rawValue, buf.bindMemory(to: UInt8.self).baseAddress, buf.count)
        }
        reschedule()
    }

    /// Arms the one-shot timer Rust asks for (long-press, demo tick, egui animations).
    private func reschedule() {
        guard let app else { return }
        timer?.invalidate()
        timer = nil
        let ms = fl_app_next_wake_ms(app)
        guard ms >= 0 else { return }
        timer = Timer.scheduledTimer(withTimeInterval: Double(ms) / 1000.0, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, let app = self.app else { return }
                fl_app_timer(app)
                self.reschedule()
            }
        }
    }
}
