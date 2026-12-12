// A UIView backed by a CAMetalLayer that Rust renders into (ADR 0071). It forwards
// touches, size, safe area and system-keyboard text, and runs a display link only while
// Rust asks for frames (render on demand: idle = 0 frames).

import QuartzCore
import UIKit

final class MetalView: UIView, UIKeyInput {
    override class var layerClass: AnyClass { CAMetalLayer.self }
    var metalLayer: CAMetalLayer { layer as! CAMetalLayer }

    weak var bridge: RustBridge?
    private var displayLink: CADisplayLink?
    private var attached = false

    override init(frame: CGRect) {
        super.init(frame: frame)
        isMultipleTouchEnabled = true
        backgroundColor = .black
        metalLayer.isOpaque = true
        metalLayer.presentsWithTransaction = false
    }

    required init?(coder: NSCoder) { fatalError("not used from a storyboard") }

    // MARK: size and safe area

    override func layoutSubviews() {
        super.layoutSubviews()
        let scale = window?.screen.scale ?? UIScreen.main.scale
        contentScaleFactor = scale
        metalLayer.contentsScale = scale
        let w = UInt32(max(1, bounds.width * scale))
        let h = UInt32(max(1, bounds.height * scale))
        metalLayer.drawableSize = CGSize(width: CGFloat(w), height: CGFloat(h))
        guard let bridge, bounds.width > 0, bounds.height > 0 else { return }
        if attached {
            bridge.resize(width: w, height: h, scale: Double(scale))
        } else {
            attached = true
            bridge.attach(layer: metalLayer, width: w, height: h, scale: Double(scale))
        }
        bridge.setInsets(safeAreaInsets)
    }

    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        bridge?.setInsets(safeAreaInsets)
    }

    // MARK: frames

    func requestFrame() {
        if displayLink == nil {
            let link = CADisplayLink(target: self, selector: #selector(tick))
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 120, preferred: 60)
            link.add(to: .main, forMode: .common)
            displayLink = link
        }
        displayLink?.isPaused = false
    }

    @objc private func tick() {
        guard let bridge else { return }
        if !bridge.frame() {
            displayLink?.isPaused = true
        }
    }

    // MARK: touches

    private func send(_ touches: Set<UITouch>, _ phase: UInt32) {
        for t in touches {
            let p = t.location(in: self)
            let id = UInt64(UInt(bitPattern: ObjectIdentifier(t).hashValue))
            bridge?.touch(id: id, phase: phase, x: Float(p.x), y: Float(p.y))
        }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) { send(touches, UInt32(FL_TOUCH_BEGAN)) }
    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) { send(touches, UInt32(FL_TOUCH_MOVED)) }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) { send(touches, UInt32(FL_TOUCH_ENDED)) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { send(touches, UInt32(FL_TOUCH_CANCELLED)) }

    // MARK: system keyboard (UIKeyInput)

    func setKeyboard(mode: UInt32) {
        let show = mode != UInt32(FL_KEYBOARD_HIDDEN)
        let wantSecure = mode == UInt32(FL_KEYBOARD_PASSWORD)
        if show {
            if isSecureTextEntry != wantSecure {
                isSecureTextEntry = wantSecure
                if isFirstResponder { reloadInputViews() }
            }
            if !isFirstResponder { becomeFirstResponder() }
        } else if isFirstResponder {
            resignFirstResponder()
        }
    }

    override var canBecomeFirstResponder: Bool { true }
    var hasText: Bool { true }
    func insertText(_ text: String) { bridge?.text(text) }
    func deleteBackward() { bridge?.key(UInt32(FL_KEY_BACKSPACE)) }
    var autocorrectionType: UITextAutocorrectionType = .no
    var autocapitalizationType: UITextAutocapitalizationType = .none
    var spellCheckingType: UITextSpellCheckingType = .no
    var isSecureTextEntry = false
    var returnKeyType: UIReturnKeyType = .done
}
