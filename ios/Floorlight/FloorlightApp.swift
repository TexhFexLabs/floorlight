// The iOS app (ADR 0071): a thin SwiftUI host around floorlight's Rust core.
// Swift owns the process, the Metal view, touches, the lifecycle, the Keychain and the
// native scanners; everything on screen is drawn by Rust (the shared egui shell).

import SwiftUI

@main
struct FloorlightApp: App {
    @StateObject private var bridge = RustBridge()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(bridge)
                .onOpenURL { url in bridge.openURL(url) }
        }
        .onChange(of: scenePhase) { _, phase in
            bridge.setPhase(phase)
        }
    }
}

struct RootView: View {
    @EnvironmentObject var bridge: RustBridge

    var body: some View {
        MetalViewHost(view: bridge.metalView)
            .ignoresSafeArea()
            .sheet(isPresented: $bridge.showQRScanner) {
                QRScannerSheet { payload in bridge.scanned(.pairingQR, payload: Data(payload.utf8)) }
            }
            .fullScreenCover(isPresented: $bridge.showRoomCapture) {
                RoomCaptureSheet(
                    onResult: { json in bridge.scanned(.room, payload: json) },
                    onCancel: { bridge.scanCancelled(.room) },
                    onError: { message in bridge.scanFailed(.room, message: message) }
                )
            }
    }
}

/// Wraps the one Metal view the bridge keeps for the app's lifetime (its layer must
/// outlive the Rust surface).
struct MetalViewHost: UIViewRepresentable {
    let view: MetalView

    func makeUIView(context: Context) -> MetalView { view }
    func updateUIView(_ uiView: MetalView, context: Context) {}
}
