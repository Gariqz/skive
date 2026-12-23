import XCTest
@testable import SkiveMac

final class ModelDecodingTests: XCTestCase {
    private let decoder = SkiveJSONCoding.makeDecoder()

    func testSnapshotResponseDecodesFullBridgePayload() throws {
        let json = """
        {
          "generated_at": "2026-12-08T08:29:33.987654321Z",
          "config": {
            "number_mode": "left",
            "theme": "dark",
            "placement": "notch_top_center",
            "offset_x": 4,
            "offset_y": -2,
            "refresh_minutes": 15,
            "hover_to_expand": true,
            "hide_in_fullscreen": true,
            "launch_at_login": false,
            "nine_router_url": "http://127.0.0.1:20128",
            "providers": [
              {
                "id": "antigravity",
                "enabled": true,
                "show_in_notch": true,
                "pinned_windows": ["session5h", "weekly7d"]
              },
              {
                "id": "git_hub_copilot",
                "enabled": true,
                "show_in_notch": false,
                "pinned_windows": ["credits", "weekly7d"]
              },
              {
                "id": "open_router",
                "enabled": true,
                "show_in_notch": true,
                "pinned_windows": ["balance", "daily"]
              }
            ]
          },
          "snapshots": [
            {
              "provider": "antigravity",
              "accounts": [
                {
                  "account_id": "acc-1",
                  "account_label": "Personal",
                  "plan_name": "Google AI Pro",
                  "windows": [
                    {
                      "kind": "session5h",
                      "label": "Session 5h",
                      "short_label": "5h",
                      "used_percent": 32.0,
                      "resets_at": "2026-12-08T11:29:33Z",
                      "window_secs": 18000,
                      "extra_detail": "Gemini pool"
                    },
                    {
                      "kind": "argon_weekly",
                      "label": "Argon Weekly",
                      "short_label": "Arg",
                      "used_percent": 65.0,
                      "resets_at": null,
                      "window_secs": 604800,
                      "extra_detail": null
                    }
                  ],
                  "fetched_at": "2026-12-08T08:29:30.123456Z",
                  "freshness": {
                    "state": "current"
                  }
                }
              ],
              "active_account_idx": 0,
              "refreshing": false
            }
          ]
        }
        """

        let data = try XCTUnwrap(json.data(using: .utf8))
        let response = try decoder.decode(SnapshotResponse.self, from: data)

        XCTAssertEqual(response.config.numberMode, .left)
        XCTAssertEqual(response.config.theme, .dark)
        XCTAssertEqual(response.config.placement, .notchTopCenter)
        XCTAssertEqual(response.config.offsetX, 4)
        XCTAssertEqual(response.config.offsetY, -2)
        XCTAssertEqual(response.config.refreshMinutes, 15)
        XCTAssertEqual(response.config.providers.count, 3)
        XCTAssertEqual(response.config.providers[1].id, .gitHubCopilot)
        XCTAssertEqual(response.config.providers[2].id, .openRouter)

        XCTAssertEqual(response.snapshots.count, 1)
        let snap = response.snapshots[0]
        XCTAssertEqual(snap.provider, .antigravity)
        let active = try XCTUnwrap(snap.activeAccount)
        XCTAssertEqual(active.accountLabel, "Personal")
        XCTAssertEqual(active.planName, "Google AI Pro")
        XCTAssertEqual(active.freshness, .current)
        XCTAssertNotNil(active.fetchedAt)
        XCTAssertEqual(active.windows.count, 2)
        XCTAssertEqual(active.windows[0].remainingPercent, 68.0, accuracy: 0.001)
        XCTAssertEqual(active.windows[0].health, .healthy)
        XCTAssertEqual(active.windows[1].health, .caution)
    }

    func testAllSixFreshnessStateVariantsDecodeCleanly() throws {
        let json = """
        [
          { "state": "current" },
          { "state": "stale", "reason": "Upstream timeout" },
          { "state": "rate_limited", "retry_at": "2026-12-08T09:00:00Z" },
          { "state": "rate_limited", "retry_at": null },
          { "state": "auth_required", "message": "Token expired" },
          { "state": "unavailable", "reason": "Host unreachable" },
          { "state": "not_configured", "hint": "Run claude login" }
        ]
        """

        let data = try XCTUnwrap(json.data(using: .utf8))
        let states = try decoder.decode([FreshnessState].self, from: data)

        XCTAssertEqual(states.count, 7)
        XCTAssertEqual(states[0], .current)
        XCTAssertEqual(states[1], .stale(reason: "Upstream timeout"))
        if case .rateLimited(let retryAt) = states[2] {
            XCTAssertNotNil(retryAt)
        } else {
            XCTFail("Expected .rateLimited with date")
        }
        XCTAssertEqual(states[3], .rateLimited(retryAt: nil))
        XCTAssertEqual(states[4], .authRequired(message: "Token expired"))
        XCTAssertEqual(states[5], .unavailable(reason: "Host unreachable"))
        XCTAssertEqual(states[6], .notConfigured(hint: "Run claude login"))
    }

    func testAll15ProvidersDecodeFromBothSerdeNamesAndSlugs() throws {
        let pairs: [(String, ProviderID)] = [
            ("antigravity", .antigravity),
            ("claude_code", .claudeCode),
            ("codex", .codex),
            ("git_hub_copilot", .gitHubCopilot),
            ("github_copilot", .gitHubCopilot),
            ("cursor", .cursor),
            ("kiro", .kiro),
            ("zai", .zai),
            ("grok", .grok),
            ("devin", .devin),
            ("command_code", .commandCode),
            ("token_harbor", .tokenHarbor),
            ("open_router", .openRouter),
            ("openrouter", .openRouter),
            ("gemini_cli", .geminiCli),
            ("nine_router", .nineRouter),
            ("local_activity", .localActivity),
        ]

        XCTAssertEqual(ProviderID.allCases.count, 15)
        for (raw, expected) in pairs {
            let data = Data("\"\(raw)\"".utf8)
            let decoded = try decoder.decode(ProviderID.self, from: data)
            XCTAssertEqual(decoded, expected, "Failed decoding \(raw)")
        }
    }

    func testQuotaWindowMathAndPaceCalculations() {
        let now = Date(timeIntervalSince1970: 1_760_000_000)

        let healthy = QuotaWindow(kind: .session5h, usedPercent: 32.0)
        XCTAssertEqual(healthy.remainingPercent, 68.0, accuracy: 0.001)
        XCTAssertEqual(healthy.displayPercent(mode: .left), 68.0, accuracy: 0.001)
        XCTAssertEqual(healthy.displayPercent(mode: .used), 32.0, accuracy: 0.001)
        XCTAssertEqual(healthy.health, .healthy)

        let caution = QuotaWindow(kind: .weekly7d, usedPercent: 65.0)
        XCTAssertEqual(caution.health, .caution)

        let critical = QuotaWindow(kind: .argonWeekly, usedPercent: 88.0)
        XCTAssertEqual(critical.health, .critical)

        // Half-elapsed 5h window
        let halfReset = now.addingTimeInterval(150 * 60)
        let halfWindow = QuotaWindow(kind: .session5h, usedPercent: 25.0, resetsAt: halfReset)
        XCTAssertEqual(halfWindow.elapsedFraction(now: now) ?? -1, 0.5, accuracy: 0.01)

        // Quarter-elapsed 5h window
        let quarterReset = now.addingTimeInterval(225 * 60)
        let quarterWindow = QuotaWindow(kind: .session5h, usedPercent: 40.0, resetsAt: quarterReset)
        XCTAssertEqual(quarterWindow.paceTickFraction(mode: .used, now: now) ?? -1, 0.25, accuracy: 0.01)
        XCTAssertEqual(quarterWindow.paceTickFraction(mode: .left, now: now) ?? -1, 0.75, accuracy: 0.01)

        // Fast burn: 50% used in 1h of 5h window -> ~1h left before exhaustion (before 4h reset)
        let fastReset = now.addingTimeInterval(4 * 3600)
        let fastSession = QuotaWindow(kind: .session5h, usedPercent: 50.0, resetsAt: fastReset)
        let eta = fastSession.paceExhaustionSeconds(now: now)
        XCTAssertNotNil(eta)
        XCTAssertEqual((eta ?? 0) / 60.0, 60.0, accuracy: 1.0)

        // Weekly window is not session-paced
        let weekly = QuotaWindow(kind: .weekly7d, usedPercent: 80.0, resetsAt: now.addingTimeInterval(5 * 86400))
        XCTAssertNil(weekly.paceExhaustionSeconds(now: now))
    }

    func testProvidersAndDoctorJSONDecode() throws {
        let providersJSON = """
        [
          {
            "id": "open_router",
            "slug": "openrouter",
            "display_name": "OpenRouter",
            "short_code": "OR",
            "subtitle_hint": "Credit balance, daily & weekly API spend",
            "enabled": true,
            "show_in_notch": false,
            "pinned_windows": ["balance", "daily"],
            "auth_detected": true,
            "supported_windows": ["balance", "daily", "weekly7d"]
          }
        ]
        """

        let providers = try decoder.decode([ProviderDescriptor].self, from: Data(providersJSON.utf8))
        XCTAssertEqual(providers.count, 1)
        XCTAssertEqual(providers[0].id, .openRouter)
        XCTAssertEqual(providers[0].slug, "openrouter")
        XCTAssertTrue(providers[0].authDetected)
        XCTAssertEqual(providers[0].supportedWindows, [.balance, .daily, .weekly7d])

        let doctorJSON = """
        {
          "version": "0.3.0",
          "os": "macos",
          "arch": "aarch64",
          "app_data_dir": "/tmp/skive",
          "config_path": "/tmp/skive/config.json",
          "config_exists": true,
          "refresh_minutes": 5,
          "detected_count": 2,
          "enabled_count": 4,
          "providers": [
            {
              "id": "antigravity",
              "slug": "antigravity",
              "display_name": "Antigravity",
              "enabled": true,
              "show_in_notch": true,
              "auth_detected": true
            }
          ]
        }
        """
        let doctor = try decoder.decode(DoctorReport.self, from: Data(doctorJSON.utf8))
        XCTAssertEqual(doctor.os, "macos")
        XCTAssertEqual(doctor.detectedCount, 2)
        XCTAssertEqual(doctor.providers.first?.id, .antigravity)
    }

    func testAppConfigDefaultsCoverAll15Providers() {
        let cfg = AppConfig.default
        XCTAssertEqual(cfg.providers.count, 15)
        XCTAssertEqual(cfg.refreshMinutes, 5)
        XCTAssertEqual(cfg.nineRouterUrl, "http://127.0.0.1:20128")
        XCTAssertTrue(cfg.providerPref(for: .antigravity).enabled)
        XCTAssertTrue(cfg.providerPref(for: .antigravity).showInNotch)
        XCTAssertFalse(cfg.providerPref(for: .openRouter).enabled)
    }

    func testLaunchAgentPlistGenerationEscapesXML() {
        let xml = LaunchAgentManager.buildPlistXML(
            executablePath: "/Applications/Skive & Tools/Skive.app/Contents/MacOS/Skive"
        )
        XCTAssertTrue(xml.contains("<string>dev.gariqz.skive</string>"))
        XCTAssertTrue(xml.contains("Skive &amp; Tools"))
        XCTAssertTrue(xml.contains("<key>RunAtLoad</key>"))
    }

    func testCLICandidateOrderPrefersSkiveEnvThenLegacyEnv() {
        let paths = CoreBridge.candidateCLIPaths(
            bundleURL: URL(fileURLWithPath: "/Applications/Skive.app"),
            executableURL: URL(fileURLWithPath: "/Applications/Skive.app/Contents/MacOS/Skive"),
            homeDirectory: URL(fileURLWithPath: "/Users/dev"),
            environment: [
                "SKIVE_CLI_PATH": "/custom/skive-cli",
                "BRIM_CLI_PATH": "/legacy/brim-cli",
                "PATH": "/opt/bin:/usr/bin",
            ]
        ).map(\.path)

        XCTAssertEqual(paths[0], "/custom/skive-cli")
        XCTAssertEqual(paths[1], "/legacy/brim-cli")
        XCTAssertEqual(paths[2], "/Applications/Skive.app/Contents/MacOS/skive-cli")
        XCTAssertTrue(paths.contains("/opt/homebrew/bin/skive-cli"))
        XCTAssertTrue(paths.contains("/usr/local/bin/skive-cli"))
        XCTAssertTrue(paths.contains("/Users/dev/.local/bin/skive-cli"))
    }

    func testAdvisorAndStatusCachePayloadsDecodeCleanly() throws {
        let statusJSON = """
        {
          "schema_version": 1,
          "updated_at": "2026-12-08T08:30:00Z",
          "best_pool": {
            "provider": "codex",
            "display_name": "Codex",
            "window_label": "Session 5h",
            "remaining_percent": 82.0,
            "score": 84.5,
            "reason": "82% left on Session 5h",
            "switch_hint": "Route medium tasks to Codex"
          },
          "providers": [
            {
              "slug": "codex",
              "short_code": "CX",
              "display_name": "Codex",
              "window_label": "Session 5h",
              "remaining_pct": 82.0,
              "resets_at": "2026-12-08T12:00:00Z",
              "health": "healthy",
              "freshness": "current",
              "depletion_eta_mins": 210
            }
          ]
        }
        """
        let payload = try decoder.decode(StatusCachePayload.self, from: Data(statusJSON.utf8))
        XCTAssertEqual(payload.schemaVersion, 1)
        XCTAssertEqual(payload.bestPool?.provider, .codex)
        XCTAssertEqual(payload.providers.first?.depletionEtaMins, 210)
    }
}
