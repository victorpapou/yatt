import AppKit
import UserNotifications
import YattFFIBindings

/// Phase 4c: the «Помидор готов» / «Перерыв закончился» notifications with
/// action buttons. The texts are v1's, verbatim. The permission is
/// requested when the first timer run starts. Notifications go out without
/// a sound; the Glass sound plays through `NSSound` at the phase end,
/// regardless of the notification permission (owner fix 2026-12-12).
@MainActor
final class PomodoroNotifications: NSObject, UNUserNotificationCenterDelegate, @unchecked Sendable {
    static let workDoneCategory = "WORK_DONE"
    static let breakDoneCategory = "BREAK_DONE"
    private static let startBreakAction = "START_BREAK"
    private static let skipAction = "SKIP"
    private static let startWorkAction = "START_WORK"

    /// «Начать перерыв» / «Начать работу» with the phase to start.
    var onStartPhase: (@MainActor (Phase) -> Void)?
    var onSkip: (@MainActor () -> Void)?
    var onOpenWindow: (@MainActor () -> Void)?

    /// The phase the current notification's start button leads to (the
    /// `next` of the finished one).
    private var pendingStartPhase: Phase?

    private(set) var authorizationRequested = false
    private var allowed = false

    /// Called when the first timer run starts (owner phase 4c).
    @MainActor
    func requestAuthorizationIfNeeded() {
        guard !authorizationRequested else { return }
        authorizationRequested = true
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) {
            [weak self] granted, _ in
            Task { @MainActor in
                self?.allowed = granted
            }
        }
    }

    /// Registers the two action sets: after work — «Начать перерыв» and
    /// «Пропустить», after a break — «Начать работу» (owner phase 4c).
    @MainActor
    func registerCategories() {
        let startBreak = UNNotificationAction(
            identifier: Self.startBreakAction,
            title: "Начать перерыв",
            options: []
        )
        let skip = UNNotificationAction(
            identifier: Self.skipAction,
            title: "Пропустить",
            options: []
        )
        let startWork = UNNotificationAction(
            identifier: Self.startWorkAction,
            title: "Начать работу",
            options: []
        )
        let workDone = UNNotificationCategory(
            identifier: Self.workDoneCategory,
            actions: [startBreak, skip],
            intentIdentifiers: [],
            options: []
        )
        let breakDone = UNNotificationCategory(
            identifier: Self.breakDoneCategory,
            actions: [startWork],
            intentIdentifiers: [],
            options: []
        )
        UNUserNotificationCenter.current().setNotificationCategories([workDone, breakDone])
    }

    /// The v1 texts (`yatt_app::app.rs`), verbatim. The Glass sound plays
    /// here, whatever the notification permission is (owner fix).
    @MainActor
    func phaseFinished(phase: Phase, next: Phase) {
        pendingStartPhase = next
        NSSound(named: "Glass")?.play()
        let title: String
        let body: String
        let category: String
        switch (phase, next) {
        case (.work, .longBreak):
            title = "Помидор готов"
            body = "Пора на длинный перерыв"
            category = Self.workDoneCategory
        case (.work, _):
            title = "Помидор готов"
            body = "Пора на перерыв"
            category = Self.workDoneCategory
        case (_, .work):
            title = "Перерыв закончился"
            body = "Пора работать"
            category = Self.breakDoneCategory
        default:
            title = "Фаза закончилась"
            body = "Следующая фаза готова"
            category = Self.workDoneCategory
        }
        post(title: title, body: body, category: category)
    }

    @MainActor
    private func post(title: String, body: String, category: String) {
        guard allowed else { return }
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.categoryIdentifier = category
        // No notification sound: the app plays Glass itself (owner fix).
        let request = UNNotificationRequest(
            identifier: UUID().uuidString,
            content: content,
            trigger: nil
        )
        UNUserNotificationCenter.current().add(request)
    }

    // MARK: UNUserNotificationCenterDelegate (called off the main thread)

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        // The delegate calls back immediately, so the completion may fire
        // before the main-thread work.
        completionHandler()
        let action = response.actionIdentifier
        Task { @MainActor [weak self] in
            switch action {
            case Self.startBreakAction, Self.startWorkAction:
                // The button leads to the phase the notification announced;
                // never pauses (owner fix: start only).
                if let target = self?.pendingStartPhase {
                    self?.onStartPhase?(target)
                }
            case Self.skipAction:
                self?.onSkip?()
            default:
                // A tap on the notification body opens the window (owner 4c).
                self?.onOpenWindow?()
            }
        }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didOpen notification: UNNotification
    ) {
        Task { @MainActor [weak self] in
            self?.onOpenWindow?()
        }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        // Show the banner even when the app is frontmost, as v1 did.
        completionHandler([.banner, .sound])
    }
}
