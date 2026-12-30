# Release scans

A scheduled Cloudflare Worker checks the public releases of [Unlatch](https://github.com/MoncefAfif/Unlatch/releases) every five minutes. It can run while the maintainer's computer is offline. The Worker has no public HTTP route. Release announcements use a separate service.

## Publishing a Windows build

Attach the portable Windows x64 `Unlatch.exe` and `SHA256SUMS.txt` before publishing. Use a version tag such as `v0.5.0` or `v0.5.0-rc.1`. The checksum file must contain a single entry for the executable with the lowercase SHA-256, two spaces and the exact filename. The direct upload limit is 32 MiB.

The scanner downloads these two public files anonymously. It checks their sizes and GitHub digests, then matches the executable against the checksum file. It never executes a release. Only the verified executable is submitted to [VirusTotal](https://docs.virustotal.com/reference/files-scan), where it can be shared with the security community. A recent report for identical bytes can be reused. Older reports are refreshed by hash.

A SQLite-backed Durable Object tracks releases and pending analyses across invocations. The scanner processes one file per check. The README shows the latest stable build with its checksum, dated report link and counts. Prereleases and previous releases appear separately. Failures, timeouts and unsupported engines are excluded from the count of reporting engines. A pending result or an unsuccessful lookup cannot produce a zero-detection badge.

If an analysis status check fails, the scanner can recover through an independent file lookup. The SHA-256 must match the verified release, and the report must be fresh and newer than the previous scan. HTTP errors such as rate limits defer the check. The scanner never derives results from a failed status response.

The initial v0.4.1 report is read once by hash. Its review warning is maintained separately while it remains the current stable version. Earlier releases are outside the scan window.

## Sync a completed manual reanalysis

When a new stable version takes over, the Worker automatically checks the outgoing release by verified SHA-256 once before rendering its history row. It can also sync a manual reanalysis for any tracked version after v0.4.1. Wait until VirusTotal finishes, then add this hidden line to the GitHub release notes for that exact file. Replace the placeholder with the full lowercase SHA-256.

```html
<!-- unlatch:sync-scan <sha256> 1 -->
```

Increase the number for each subsequent request. The Worker checks the file report without uploading or starting another analysis. It accepts only a newer analysis for the same verified hash, including newly reported detections. A successful lookup with no newer data consumes the request. Failed lookups back off and preserve the last confirmed result. Idle ticks make no VirusTotal requests.

## Maintenance

Keep the two `unlatch:release-scan` comments in the main README. The Worker reads the current file before updating the marked section. If the file changes concurrently, it retries with the newest copy. Never put secrets in this directory or in a commit.

The deployment uses two encrypted Worker secrets.

- `VT_API_KEY` is a [VirusTotal key](https://docs.virustotal.com/reference/authentication) for the release scanner. Check the [licensing and request limits](https://docs.virustotal.com/reference/public-vs-premium-api) for your use.
- `UNLATCH_TOKEN` is a fine-grained GitHub token restricted to this repository with Contents read and write. Renew it in Cloudflare before it expires.

Run the offline tests with Node 22 or newer and deploy from this directory with an authenticated Wrangler CLI. Preserve both secrets and the Durable Object binding across deploys.

```sh
node --test *.test.mjs
wrangler deploy --dry-run
wrangler deploy --keep-vars
```

If updates stop, check scheduled invocation errors in Cloudflare, token expiry, the release asset names and checksums, and whether main still permits direct README commits. Fix the cause and allow the next check to retry. Do not remove a detection warning based on a failed scan.
