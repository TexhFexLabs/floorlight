// The room scan (RoomPlan; ADR 0074). RoomCaptureView guides the scan; the result is
// RoomPlan's own Codable CapturedRoom, encoded as JSON and imported by Rust
// (crates/house/src/import/roomplan.rs). Needs a device with LiDAR.

import RoomPlan
import SwiftUI
import UIKit

struct RoomCaptureSheet: UIViewControllerRepresentable {
    let onResult: (Data) -> Void

    func makeUIViewController(context: Context) -> RoomCaptureController {
        let c = RoomCaptureController()
        c.onResult = onResult
        return c
    }

    func updateUIViewController(_ controller: RoomCaptureController, context: Context) {}
}

final class RoomCaptureController: UIViewController, RoomCaptureViewDelegate, RoomCaptureSessionDelegate {
    var onResult: ((Data) -> Void)?
    private var captureView: RoomCaptureView!
    private var finalResult: CapturedRoom?

    override func viewDidLoad() {
        super.viewDidLoad()
        captureView = RoomCaptureView(frame: view.bounds)
        captureView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        captureView.delegate = self
        captureView.captureSession.delegate = self
        view.addSubview(captureView)
        let done = UIButton(type: .system, primaryAction: UIAction(title: NSLocalizedString("Done", comment: "")) { [weak self] _ in
            self?.captureView.captureSession.stop()
        })
        done.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(done)
        NSLayoutConstraint.activate([
            done.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor, constant: -16),
            done.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        captureView.captureSession.run(configuration: RoomCaptureSession.Configuration())
    }

    func captureView(shouldPresent roomDataForProcessing: CapturedRoomData, error: Error?) -> Bool { true }

    func captureView(didPresent processedResult: CapturedRoom, error: Error?) {
        finalResult = processedResult
        guard let data = try? JSONEncoder().encode(processedResult) else {
            NSLog("floorlight: cannot encode the room scan")
            return
        }
        onResult?(data)
    }
}
