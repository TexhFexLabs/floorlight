// The room scan (RoomPlan; ADR 0074). RoomCaptureView guides the scan; the result is
// RoomPlan's own Codable CapturedStructure (StructureBuilder, iOS 17), encoded as JSON
// and imported by Rust (crates/house/src/import/roomplan.rs). If the structure cannot
// be built, the single CapturedRoom is sent instead (the importer reads both). Needs a
// device with LiDAR; without one, RustBridge offers a RoomPlan export file from Files
// instead (owner decision E11).
//
// The sheet is a full-screen cover, so it always offers a way out: Cancel, and every
// failure dismisses it with a message (review phase-13 I5).

import RoomPlan
import SwiftUI
import UIKit

struct RoomCaptureSheet: UIViewControllerRepresentable {
    let onResult: (Data) -> Void
    let onCancel: () -> Void
    let onError: (String) -> Void

    func makeUIViewController(context: Context) -> RoomCaptureController {
        let c = RoomCaptureController()
        c.onResult = onResult
        c.onCancel = onCancel
        c.onError = onError
        return c
    }

    func updateUIViewController(_ controller: RoomCaptureController, context: Context) {}
}

final class RoomCaptureController: UIViewController, RoomCaptureViewDelegate, RoomCaptureSessionDelegate {
    var onResult: ((Data) -> Void)?
    var onCancel: (() -> Void)?
    var onError: ((String) -> Void)?
    private var captureView: RoomCaptureView!
    /// One answer per sheet: a result, a cancel or an error.
    private var finished = false

    override func viewDidLoad() {
        super.viewDidLoad()
        captureView = RoomCaptureView(frame: view.bounds)
        captureView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        captureView.delegate = self
        captureView.captureSession.delegate = self
        view.addSubview(captureView)
        // icon buttons: the app has no .strings files; Rust draws all other text
        let cancel = button("xmark", label: "Cancel") { [weak self] in self?.cancel() }
        let done = button("checkmark", label: "Done") { [weak self] in
            self?.captureView.captureSession.stop()
        }
        NSLayoutConstraint.activate([
            cancel.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor, constant: 16),
            cancel.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
            done.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor, constant: -16),
            done.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
        ])
    }

    private func button(_ symbol: String, label: String, action: @escaping () -> Void) -> UIButton {
        var config = UIButton.Configuration.filled()
        config.image = UIImage(systemName: symbol)
        config.cornerStyle = .capsule
        let b = UIButton(configuration: config, primaryAction: UIAction { _ in action() })
        b.accessibilityLabel = label
        b.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(b)
        return b
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        captureView.captureSession.run(configuration: RoomCaptureSession.Configuration())
    }

    private func cancel() {
        guard !finished else { return }
        finished = true
        captureView.captureSession.stop()
        onCancel?()
    }

    private func fail(_ message: String) {
        guard !finished else { return }
        finished = true
        NSLog("floorlight: room scan failed: %@", message)
        onError?(message)
    }

    // MARK: RoomCaptureSessionDelegate

    func captureSession(_ session: RoomCaptureSession, didEndWith data: CapturedRoomData, error: Error?) {
        if let error { fail(error.localizedDescription) }
    }

    // MARK: RoomCaptureViewDelegate

    func captureView(shouldPresent roomDataForProcessing: CapturedRoomData, error: Error?) -> Bool {
        if let error {
            fail(error.localizedDescription)
            return false
        }
        return !finished
    }

    func captureView(didPresent processedResult: CapturedRoom, error: Error?) {
        if let error {
            fail(error.localizedDescription)
            return
        }
        guard !finished else { return }
        Task { @MainActor in
            let data: Data
            do {
                let structure = try await StructureBuilder(options: [.beautifyObjects])
                    .capturedStructure(from: [processedResult])
                data = try JSONEncoder().encode(structure)
            } catch {
                NSLog("floorlight: no CapturedStructure (%@); sending the room", error.localizedDescription)
                guard let room = try? JSONEncoder().encode(processedResult) else {
                    fail("The room scan could not be saved.")
                    return
                }
                data = room
            }
            guard !finished else { return }
            finished = true
            onResult?(data)
        }
    }
}
