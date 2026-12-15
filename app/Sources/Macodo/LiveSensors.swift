import AppKit
import Foundation
import IOKit
import IOKit.hid
import simd

struct Vec3: Sendable, Equatable {
    var x: Double = 0
    var y: Double = 0
    var z: Double = 0

    var magnitude: Double { (x * x + y * y + z * z).squareRoot() }
}

struct ImuSample: Sendable {
    let t: Double
    let accel: Vec3
    let gyro: Vec3
    let vibrationG: Double
}

struct LiveSensorSnapshot: Sendable {
    let accelAvailable: Bool
    let gyroAvailable: Bool
    let lidAvailable: Bool
    let accel: Vec3
    let gyro: Vec3
    let vibrationG: Double
    let peakVibrationG: Double
    let attitude: simd_quatf
    let rollDeg: Double
    let pitchDeg: Double
    let yawDeg: Double
    let lidAngle: Double?
    let imuTempC: Double?
    let sampleRateHz: Double
    let history: [ImuSample]
}

/// フタの角度センサー（HID: Usage Page 0x20 / Usage 0x8A, Product "las"）のリアルタイム読み取り。
/// 画面を開いている間だけ使い、閉じたら `close()` / `deinit` で確実に解放する。
final class LidAngleReader {
    private var device: IOHIDDevice?

    init?() {
        var iter: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOHIDDevice"), &iter) == KERN_SUCCESS else {
            return nil
        }
        defer { IOObjectRelease(iter) }
        while case let svc = IOIteratorNext(iter), svc != 0 {
            defer { IOObjectRelease(svc) }
            let up = Self.intProp(svc, "PrimaryUsagePage")
            let u = Self.intProp(svc, "PrimaryUsage")
            if up == 0x20, u == 0x8A, let dev = IOHIDDeviceCreate(kCFAllocatorDefault, svc) {
                if IOHIDDeviceOpen(dev, IOOptionBits(kIOHIDOptionsTypeNone)) == kIOReturnSuccess {
                    self.device = dev
                    return
                }
            }
        }
        return nil
    }

    func read() -> Double? {
        guard let dev = device else { return nil }
        var buf = [UInt8](repeating: 0, count: 16)
        var len = buf.count
        let kr = IOHIDDeviceGetReport(dev, kIOHIDReportTypeFeature, 1, &buf, &len)
        guard kr == kIOReturnSuccess, len >= 3, buf[0] == 1 else { return nil }
        let v = Double(Int(buf[1]) | (Int(buf[2]) << 8))
        return (0.0...360.0).contains(v) ? v : nil
    }

    func close() {
        if let dev = device {
            IOHIDDeviceClose(dev, IOOptionBits(kIOHIDOptionsTypeNone))
            device = nil
        }
    }

    deinit { close() }

    private static func intProp(_ svc: io_registry_entry_t, _ key: String) -> Int? {
        guard let v = IORegistryEntryCreateCFProperty(svc, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue() else {
            return nil
        }
        return (v as? NSNumber)?.intValue
    }
}

/// 6 軸 IMU（加速度 + ジャイロ）を SceneKit の本体姿勢クォータニオン（+X 右, +Y 上, +Z 手前）に融合する Mahony AHRS フィルタ。
struct MahonyAHRS {
    private(set) var q = simd_quatd(ix: 0, iy: 0, iz: 0, r: 1)
    private var gyroBias = SIMD3<Double>(0, 0, 0)
    private var biasSamples = 0
    private var initialized = false

    mutating func update(accel: Vec3, gyro: Vec3, hasAccel: Bool, hasGyro: Bool, dt: Double) {
        let clampedDt = max(0.001, min(0.1, dt))
        // Apple SPU IMU 座標系（+X 右, +Y 奥, +Z 上、静止時 g = (0, 0, -1)）→ SceneKit 座標系（+X 右, +Y 上, +Z 手前）
        let aScn = SIMD3<Double>(accel.x, accel.z, -accel.y)
        let aLen = simd_length(aScn)
        let wRaw = SIMD3<Double>(gyro.x, gyro.z, -gyro.y) * (.pi / 180.0)

        if !initialized, hasAccel, aLen > 0.5 {
            let gMeas = aScn / aLen
            let gDown = SIMD3<Double>(0, -1, 0)
            let dot = simd_dot(gMeas, gDown)
            if dot < -0.9999 {
                q = simd_quatd(angle: .pi, axis: SIMD3<Double>(1, 0, 0))
            } else {
                q = simd_normalize(simd_quatd(from: gMeas, to: gDown))
            }
            initialized = true
        }

        // 静止時のジャイロゼロ点バイアスを自動追従（机上でのヨードリフトを抑える）
        let stillAccel = !hasAccel || abs(aLen - 1.0) < 0.045
        let stillGyro = hasGyro && simd_length(wRaw) < (1.6 * .pi / 180.0)
        if stillAccel && stillGyro {
            let alpha = biasSamples < 30 ? 0.08 : 0.01
            gyroBias = gyroBias * (1.0 - alpha) + wRaw * alpha
            biasSamples += 1
        }

        var omega = hasGyro ? (wRaw - gyroBias) : SIMD3<Double>(0, 0, 0)
        // 微小ノイズの不感帯（0.09 deg/s 未満は静止とみなす）
        if hasGyro && stillAccel && simd_length(omega) < (0.09 * .pi / 180.0) {
            omega = .zero
        }

        // 加速度による重力方向補正（強い衝撃・振動中は補正を止めて姿勢の暴れを防ぐ）
        if hasAccel, (0.75...1.25).contains(aLen) {
            let gMeas = aScn / aLen
            let gEst = q.inverse.act(SIMD3<Double>(0, -1, 0))
            let err = simd_cross(gMeas, gEst)
            let kp = hasGyro ? 2.4 : 6.0
            omega += kp * err
        }

        let mag = simd_length(omega)
        if mag > 1e-9 {
            let dq = simd_quatd(angle: mag * clampedDt, axis: omega / mag)
            q = simd_normalize(q * dq)
        }
    }

    /// 水平姿勢（ロール・ピッチ）は保ったまま、ヨー角だけ 0° に戻し、ジャイロバイアスを再学習する。
    mutating func resetYaw() {
        let front = q.act(SIMD3<Double>(0, 0, 1))
        let yaw = atan2(front.x, front.z)
        q = simd_normalize(simd_quatd(angle: -yaw, axis: SIMD3<Double>(0, 1, 0)) * q)
        biasSamples = 0
    }

    func eulerDegrees() -> (roll: Double, pitch: Double, yaw: Double) {
        let right = q.act(SIMD3<Double>(1, 0, 0))
        let up = q.act(SIMD3<Double>(0, 1, 0))
        let front = q.act(SIMD3<Double>(0, 0, 1))
        let roll = atan2(-right.y, up.y) * 180.0 / .pi
        let pitch = asin(max(-1.0, min(1.0, front.y))) * 180.0 / .pi
        let yaw = atan2(front.x, front.z) * 180.0 / .pi
        return (roll, pitch, yaw)
    }

    var simdQuatf: simd_quatf {
        simd_quatf(ix: Float(q.imag.x), iy: Float(q.imag.y), iz: Float(q.imag.z), r: Float(q.real))
    }
}

/// 22 バイトの Apple SPU HID レポート（Q16.16 固定小数 x/y/z + 任意でダイ温度）を復号する。
func decodeSPUReport(_ ptr: UnsafePointer<UInt8>, length: Int) -> (vec: Vec3, tempC: Double?)? {
    guard length >= 18 else { return nil }
    func readI32(_ offset: Int) -> Int32 {
        var v: Int32 = 0
        memcpy(&v, ptr.advanced(by: offset), 4)
        return Int32(littleEndian: v)
    }
    let vec = Vec3(
        x: Double(readI32(6)) / 65536.0,
        y: Double(readI32(10)) / 65536.0,
        z: Double(readI32(14)) / 65536.0
    )
    var tempC: Double? = nil
    if length >= 22 {
        let t = Double(readI32(18)) / 65536.0
        if (5.0...120.0).contains(t) { tempC = t }
    }
    return (vec, tempC)
}

/// バックグラウンドスレッドで SPU HID（accel / gyro）とフタ角度（las）を購読し、
/// 30 Hz でスナップショットを届けるワーカー。終了時にドライバの起動プロパティを元に戻す。
private final class LiveSensorWorker {
    private let onSnapshot: @Sendable (LiveSensorSnapshot) -> Void
    private var thread: Thread?
    private let lock = NSLock()
    private var runLoop: CFRunLoop?
    private var stopRequested = false
    private var resetYawRequested = false
    private var clearPeakRequested = false

    init(onSnapshot: @escaping @Sendable (LiveSensorSnapshot) -> Void) {
        self.onSnapshot = onSnapshot
    }

    func start() {
        let t = Thread { [weak self] in self?.run() }
        t.name = "macodo-live-sensors"
        t.qualityOfService = .userInteractive
        thread = t
        t.start()
    }

    func stop() {
        lock.lock()
        stopRequested = true
        let rl = runLoop
        lock.unlock()
        if let rl { CFRunLoopStop(rl) }
    }

    func requestResetYaw() {
        lock.lock()
        resetYawRequested = true
        lock.unlock()
    }

    func requestClearPeak() {
        lock.lock()
        clearPeakRequested = true
        lock.unlock()
    }

    private final class State {
        let startTime = CFAbsoluteTimeGetCurrent()
        var accel = Vec3(x: 0, y: 0, z: -1)
        var gyro = Vec3()
        var hasAccelSample = false
        var hasGyroSample = false
        var accelAvailable = false
        var gyroAvailable = false
        var lidAvailable = false
        var lidAngle: Double?
        var imuTempC: Double?
        var peakVibrationG = 0.0
        var ahrs = MahonyAHRS()
        var lastFusionTime = CFAbsoluteTimeGetCurrent()
        var history: [ImuSample] = []
        var accelCount = 0
        var rateWindowStart = CFAbsoluteTimeGetCurrent()
        var sampleRateHz = 0.0
        var accelBuf = [UInt8](repeating: 0, count: 64)
        var gyroBuf = [UInt8](repeating: 0, count: 64)
        var las: LidAngleReader?
    }

    private func run() {
        let rl = CFRunLoopGetCurrent()!
        lock.lock()
        if stopRequested {
            lock.unlock()
            return
        }
        runLoop = rl
        lock.unlock()

        let state = State()
        let drivers = wakeSPUDrivers()
        var opened: [(IOHIDDevice, Unmanaged<State>)] = []

        func openSPU(usage: Int, isAccel: Bool) -> Bool {
            var iter: io_iterator_t = 0
            guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("AppleSPUHIDDevice"), &iter) == KERN_SUCCESS else {
                return false
            }
            defer { IOObjectRelease(iter) }
            while case let svc = IOIteratorNext(iter), svc != 0 {
                defer { IOObjectRelease(svc) }
                guard Self.intProp(svc, "PrimaryUsagePage") == 0xFF00,
                      Self.intProp(svc, "PrimaryUsage") == usage,
                      let dev = IOHIDDeviceCreate(kCFAllocatorDefault, svc) else { continue }
                guard IOHIDDeviceOpen(dev, IOOptionBits(kIOHIDOptionsTypeNone)) == kIOReturnSuccess else { continue }
                let ptr = Unmanaged.passRetained(state)
                if isAccel {
                    state.accelBuf.withUnsafeMutableBufferPointer { bp in
                        IOHIDDeviceRegisterInputReportCallback(dev, bp.baseAddress!, bp.count, { ctx, _, _, _, _, report, len in
                            let st = Unmanaged<State>.fromOpaque(ctx!).takeUnretainedValue()
                            guard let decoded = decodeSPUReport(report, length: len) else { return }
                            let now = CFAbsoluteTimeGetCurrent()
                            let dt = now - st.lastFusionTime
                            st.lastFusionTime = now
                            st.accel = decoded.vec
                            if let t = decoded.tempC { st.imuTempC = t }
                            st.hasAccelSample = true
                            st.accelCount += 1
                            st.ahrs.update(accel: st.accel, gyro: st.gyro, hasAccel: true, hasGyro: st.hasGyroSample, dt: dt)
                            let vib = abs(st.accel.magnitude - 1.0)
                            if vib > st.peakVibrationG { st.peakVibrationG = vib }
                            st.history.append(ImuSample(t: now - st.startTime, accel: st.accel, gyro: st.gyro, vibrationG: vib))
                            if st.history.count > 180 { st.history.removeFirst(st.history.count - 180) }
                        }, ptr.toOpaque())
                    }
                } else {
                    state.gyroBuf.withUnsafeMutableBufferPointer { bp in
                        IOHIDDeviceRegisterInputReportCallback(dev, bp.baseAddress!, bp.count, { ctx, _, _, _, _, report, len in
                            let st = Unmanaged<State>.fromOpaque(ctx!).takeUnretainedValue()
                            guard let decoded = decodeSPUReport(report, length: len) else { return }
                            st.gyro = decoded.vec
                            st.hasGyroSample = true
                            if !st.accelAvailable {
                                let now = CFAbsoluteTimeGetCurrent()
                                let dt = now - st.lastFusionTime
                                st.lastFusionTime = now
                                st.ahrs.update(accel: st.accel, gyro: st.gyro, hasAccel: false, hasGyro: true, dt: dt)
                            }
                        }, ptr.toOpaque())
                    }
                }
                IOHIDDeviceScheduleWithRunLoop(dev, rl, CFRunLoopMode.defaultMode.rawValue)
                opened.append((dev, ptr))
                return true
            }
            return false
        }

        state.accelAvailable = openSPU(usage: 3, isAccel: true)
        state.gyroAvailable = openSPU(usage: 9, isAccel: false)
        state.las = LidAngleReader()
        state.lidAvailable = state.las != nil
        state.lidAngle = state.las?.read()

        // 30 Hz でフタ角度の読み取りと UI スナップショット送出を行う
        let timer = CFRunLoopTimerCreateWithHandler(kCFAllocatorDefault, CFAbsoluteTimeGetCurrent(), 1.0 / 30.0, 0, 0) { [weak self] _ in
            guard let self else { return }
            self.lock.lock()
            let doReset = self.resetYawRequested
            let doClear = self.clearPeakRequested
            self.resetYawRequested = false
            self.clearPeakRequested = false
            self.lock.unlock()

            if doReset { state.ahrs.resetYaw() }
            if doClear { state.peakVibrationG = 0 }
            if let a = state.las?.read() { state.lidAngle = a }

            let now = CFAbsoluteTimeGetCurrent()
            let elapsed = now - state.rateWindowStart
            if elapsed >= 0.5 {
                state.sampleRateHz = Double(state.accelCount) / elapsed
                state.accelCount = 0
                state.rateWindowStart = now
            }

            let e = state.ahrs.eulerDegrees()
            let vib = state.hasAccelSample ? abs(state.accel.magnitude - 1.0) : 0
            let snap = LiveSensorSnapshot(
                accelAvailable: state.accelAvailable,
                gyroAvailable: state.gyroAvailable,
                lidAvailable: state.lidAvailable,
                accel: state.accel,
                gyro: state.gyro,
                vibrationG: vib,
                peakVibrationG: state.peakVibrationG,
                attitude: state.ahrs.simdQuatf,
                rollDeg: e.roll,
                pitchDeg: e.pitch,
                yawDeg: e.yaw,
                lidAngle: state.lidAngle,
                imuTempC: state.imuTempC,
                sampleRateHz: state.sampleRateHz,
                history: state.history
            )
            self.onSnapshot(snap)
        }
        CFRunLoopAddTimer(rl, timer, .defaultMode)

        CFRunLoopRun()

        // 後始末（スレッド終了時に必ず HID を閉じて SPU をスリープに戻す）
        CFRunLoopRemoveTimer(rl, timer, .defaultMode)
        CFRunLoopTimerInvalidate(timer)
        for (dev, ptr) in opened {
            IOHIDDeviceUnscheduleFromRunLoop(dev, rl, CFRunLoopMode.defaultMode.rawValue)
            IOHIDDeviceClose(dev, IOOptionBits(kIOHIDOptionsTypeNone))
            ptr.release()
        }
        state.las?.close()
        sleepSPUDrivers(drivers)

        lock.lock()
        runLoop = nil
        lock.unlock()
    }

    private func wakeSPUDrivers() -> [io_service_t] {
        var iter: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("AppleSPUHIDDriver"), &iter) == KERN_SUCCESS else {
            return []
        }
        defer { IOObjectRelease(iter) }
        var woken: [io_service_t] = []
        while case let svc = IOIteratorNext(iter), svc != 0 {
            let prod = Self.strProp(svc, "Product") ?? ""
            if prod == "accel" || prod == "gyro" {
                Self.setIntProp(svc, "SensorPropertyReportingState", 1)
                Self.setIntProp(svc, "SensorPropertyPowerState", 1)
                Self.setIntProp(svc, "ReportInterval", 16000)
                woken.append(svc)
            } else {
                IOObjectRelease(svc)
            }
        }
        return woken
    }

    private func sleepSPUDrivers(_ drivers: [io_service_t]) {
        for svc in drivers {
            Self.setIntProp(svc, "SensorPropertyReportingState", 0)
            Self.setIntProp(svc, "SensorPropertyPowerState", 0)
            Self.setIntProp(svc, "ReportInterval", 0)
            IOObjectRelease(svc)
        }
    }

    private static func setIntProp(_ svc: io_registry_entry_t, _ key: String, _ val: Int32) {
        var v = val
        let num = CFNumberCreate(kCFAllocatorDefault, .sInt32Type, &v)!
        _ = IORegistryEntrySetCFProperty(svc, key as CFString, num)
    }

    private static func intProp(_ svc: io_registry_entry_t, _ key: String) -> Int? {
        guard let v = IORegistryEntryCreateCFProperty(svc, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue() else {
            return nil
        }
        return (v as? NSNumber)?.intValue
    }

    private static func strProp(_ svc: io_registry_entry_t, _ key: String) -> String? {
        IORegistryEntryCreateCFProperty(svc, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue() as? String
    }
}

/// UI から扱うライブセンサー管理。タブを開いている間だけ稼働する。
@Observable
@MainActor
final class LiveSensorManager {
    var running = false
    var paused = false
    var accelAvailable = false
    var gyroAvailable = false
    var lidAvailable = false
    var accel = Vec3(x: 0, y: 0, z: -1)
    var gyro = Vec3()
    var vibrationG = 0.0
    var peakVibrationG = 0.0
    var attitude = simd_quatf(ix: 0, iy: 0, iz: 0, r: 1)
    var rollDeg = 0.0
    var pitchDeg = 0.0
    var yawDeg = 0.0
    var lidAngle: Double = 110
    var imuTempC: Double?
    var sampleRateHz = 0.0
    var history: [ImuSample] = []

    private var worker: LiveSensorWorker?
    private var termObserver: NSObjectProtocol?

    var anyAvailable: Bool { accelAvailable || gyroAvailable || lidAvailable }

    func start(fallbackLidAngle: Double? = nil) {
        guard worker == nil else { return }
        if let a = fallbackLidAngle { lidAngle = a }
        running = true
        let w = LiveSensorWorker { [weak self] snap in
            Task { @MainActor [weak self] in
                guard let self, self.running, !self.paused else { return }
                self.accelAvailable = snap.accelAvailable
                self.gyroAvailable = snap.gyroAvailable
                self.lidAvailable = snap.lidAvailable
                self.accel = snap.accel
                self.gyro = snap.gyro
                self.vibrationG = snap.vibrationG
                self.peakVibrationG = snap.peakVibrationG
                self.attitude = snap.attitude
                self.rollDeg = snap.rollDeg
                self.pitchDeg = snap.pitchDeg
                self.yawDeg = snap.yawDeg
                if let a = snap.lidAngle { self.lidAngle = a }
                self.imuTempC = snap.imuTempC
                self.sampleRateHz = snap.sampleRateHz
                self.history = snap.history
            }
        }
        worker = w
        w.start()
        termObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.willTerminateNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in self?.stop() }
        }
    }

    func stop() {
        running = false
        worker?.stop()
        worker = nil
        if let obs = termObserver {
            NotificationCenter.default.removeObserver(obs)
            termObserver = nil
        }
    }

    func resetYaw() { worker?.requestResetYaw() }
    func clearPeak() {
        peakVibrationG = 0
        worker?.requestClearPeak()
    }
}
