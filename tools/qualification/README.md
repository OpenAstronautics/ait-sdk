# Windows native qualification helpers

Use `WindowsQualification` with a child process started by the test and the absolute path of its verified executable. Supply a Unix-millisecond timestamp sampled immediately before launch. The test must use an isolated synthetic application state directory. PowerShell 7 with local Windows process-query access is required.

- `snapshot()` records process identities and cumulative CPU, private bytes, and working set for the owned tree. Working-set totals can include shared pages. Observe during application readiness and each important workload while the process tree is still live.
- `waitForPage({port, origin, timeoutMs})` accepts one page from the supplied loopback DevTools endpoint. The listener must belong to the observed tree. Supply the port assigned to this test and the application's exact origin. An unavailable listener-owner query fails readiness.
- `waitForExit()` checks every previously observed identity. The product harness requests a normal close, records any product-specific forced cleanup, and checks that an exit is graceful before granting a pass. An unverified identity remains in the returned survivors. A pass cannot be inferred without a live identity snapshot.

Run the fixture checks with `node --test tools/qualification/native-windows.test.cjs`. The test process requires access to local Windows process and loopback listener metadata. The fixture uses only Node, a task-owned loopback listener and a child process. Product acceptance still requires each product’s actual native workflow and exact candidate.

The qualification helper does not change host settings, launch external applications, grant runtime capability, or get installed with product packages.

Process metadata and listener ownership use the Windows query surfaces. [Win32 Process](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process) · [Get-NetTCPConnection](https://learn.microsoft.com/en-us/powershell/module/nettcpip/get-nettcpconnection?view=windowsserver2025-ps)
