import { listReleases, latestRelease, verifyAsset } from './assets.mjs'
import { BASELINE, ORIGINAL, render } from './readme.mjs'

// The anchor is verified once to test the live integration. Existing releases are never re-uploaded.
const START = '2026-12-27T21:43:24Z'
const MIN = 60000
const safeErrors = new Set([
  'VirusTotal request failed', 'Invalid VirusTotal JSON', 'Invalid VirusTotal response',
  'VirusTotal file identity mismatch', 'Invalid VirusTotal report', 'Invalid VirusTotal engine result',
  'Inconsistent VirusTotal counts', 'VirusTotal analysis identity mismatch', 'Invalid VirusTotal analysis status',
])
function failureReason(error, fallback) {
  const message = error?.message
  const status = /^(?:VirusTotal returned HTTP|Asset download returned) [0-9]{3}$/
  return safeErrors.has(message) || (typeof message === 'string' && status.test(message)) ? message : fallback
}
const signature = r => JSON.stringify([r.id, r.tag_name, r.prerelease, r.published_at,
  (r.assets ?? []).filter(a => /^(unlatch\.exe|sha256sums\.txt)$/i.test(a.name))
    .map(a => [a.name, a.id, a.state, a.digest, a.size]).sort()])

function reconcile(state, releases, latest) {
  const ids = new Set(releases.map(r => String(r.id)))
  if (!ids.has(String(latest.id))) throw new Error('Latest release not in discovery window')
  for (const id of Object.keys(state.jobs)) {
    if (!ids.has(id)) {
      delete state.jobs[id]
      state.dirty = true
    }
  }
  if (state.latest !== latest.id) {
    const previous = state.jobs[state.latest]
    if (previous?.report && previous.id !== BASELINE) previous.syncHistory = true
    state.latest = latest.id
    state.dirty = true
  }
  for (const release of releases) {
    const key = signature(release)
    const { id, tag_name: tag, prerelease: preview } = release
    if (state.jobs[id]?.key === key) continue
    state.jobs[id] = { id, tag, key, preview, published: Date.parse(release.published_at),
      attempts: 0, next: 0 }
    state.dirty = true
  }
}

// Maintainers can request a lookup after a manual reanalysis with a note in
// that release's body. The release text never supplies a URL, verdict or file.
// An increasing revision makes each request idempotent across scheduler ticks.
function requestedSync(release, job) {
  if (typeof release.body !== 'string') return 0
  const match = /^<!-- unlatch:sync-scan ([a-f0-9]{64}) ([1-9][0-9]{0,9}) -->\r?$/m.exec(release.body)
  return match && match[1] === job.hash ? Number(match[2]) : 0
}

async function syncReport(state, releases, vt, now) {
  for (const release of releases) {
    const job = state.jobs[release.id]
    if (!job.report || job.id === BASELINE || (job.syncNext ?? 0) > now) continue
    const revision = requestedSync(release, job)
    if (!job.syncHistory && revision <= (job.synced ?? 0)) continue
    try {
      const fresh = await vt.lookup(job.hash)
      if (!fresh || fresh.hash !== job.hash || !Number.isSafeInteger(fresh.date) ||
          !Number.isSafeInteger(fresh.total) || fresh.total <= 0 || fresh.date * 1000 > now + MIN) {
        throw new Error('Invalid VirusTotal report')
      }
      // The VT client checks the per-engine results against the totals. A
      // missing, old or equal-time report can never erase a newer finding.
      if (fresh.date > job.report.date) {
        job.report = fresh
        state.dirty = true
      }
      job.synced = Math.max(job.synced ?? 0, revision)
      delete job.syncHistory
      delete job.syncNext
      delete job.syncFailures
      return true
    } catch (error) {
      job.syncFailures = (job.syncFailures ?? 0) + 1
      job.syncNext = now + Math.min(360, 5 * 2 ** Math.min(job.syncFailures, 7)) * MIN
      throw error
    }
  }
  return false
}

async function advance(job, release, github, vt, now, checkpoint) {
  // Does not retain the executable between invocations.
  let asset
  if (!job.hash) {
    asset = await verifyAsset(release, github.fetch)
    if (job.id === BASELINE && (job.tag !== 'v0.4.1' || asset.hash !== ORIGINAL)) {
      throw new Error('Baseline release changed')
    }
    job.hash = asset.hash
  }
  if (job.analysis) {
    let result
    try {
      result = await vt.poll(job.analysis, job.hash)
    } catch (error) {
      // A broken task endpoint must not block a new, independently verified file report.
      // Respect HTTP errors (including rate limits) and never use data from a failed poll.
      const reason = failureReason(error, 'analysis')
      if (reason.startsWith('VirusTotal returned HTTP')) throw error
      const fresh = await vt.lookup(job.hash)
      if (!fresh || fresh.hash !== job.hash || !(fresh.date > (job.previous ?? 0)) ||
          !(fresh.date * 1000 >= Math.max(job.started, job.published) - MIN)) throw error
      console.log('Unlatch release scan recovered by file hash after', reason)
      delete job.analysis
      job.report = fresh
      return
    }
    if (result === 'pending' && now - job.started < 2 * 60 * MIN) return
    delete job.analysis
    if (result === 'complete') job.completed = true
  }
  const report = await vt.lookup(job.hash)
  if (report && report.hash !== job.hash) throw new Error('Unexpected report hash')
  // A completed task can briefly precede the corresponding public file report.
  if (report && (job.id === BASELINE || report.date * 1000 >= job.published - MIN ||
      (job.completed && report.date > (job.previous ?? 0)))) {
    job.report = report
    return
  }
  if (job.id === BASELINE) throw new Error('Existing baseline report unavailable')
  // If a submission timed out after acceptance, check by hash before repeating it.
  if (job.started && now - job.started < 2 * 60 * MIN) return
  if (!report && !asset) asset = await verifyAsset(release, github.fetch)
  if (asset && asset.hash !== job.hash) throw new Error('Asset changed during verification')
  job.started = now
  job.previous = report?.date ?? 0
  job.completed = false
  await checkpoint()
  job.analysis = report ? await vt.reanalyze(job.hash) : await vt.upload(asset.bytes)
}

async function publish(github, state) {
  const current = await github.read()
  const jobs = Object.values(state.jobs).filter(j => j.hash)
  const text = render(current.text, jobs, state.latest, !state.initialized)
  if (current.text !== text) {
    const latest = await latestRelease(github.fetch)
    if (state.jobs[latest.id]?.key !== signature(latest) || latest.id !== state.latest) {
      throw new Error('Release changed before publication')
    }
    await github.write(current.sha, text, latest.tag_name)
  }
  if (state.jobs[BASELINE]?.report) state.initialized = true
  state.dirty = false
}

// At most two VirusTotal requests for a new release plus one lookup for an
// explicit sync or a stable release moving into history. No idle VT polling.
// A GitHub write failure leaves the completed analysis cached for a later retry.
export async function run(storage, github, vt, now = Date.now()) {
  const state = await storage.get('scans') ?? { jobs: {} }
  const checkpoint = () => storage.put('scans', state)
  await github.assertPublic()
  const releases = await listReleases(START, github.fetch)
  const latest = await latestRelease(github.fetch)
  const candidate = releases.find(r => r.id === latest.id)
  if (!candidate || signature(candidate) !== signature(latest)) throw new Error('Release list changed')
  reconcile(state, releases, latest)
  const job = Object.values(state.jobs).filter(j => !j.report && j.next <= now)
    .sort((a,b) => a.next - b.next || Number(b.id === state.latest) - Number(a.id === state.latest)
      || a.published - b.published)[0]
  let failure
  if (job) {
    const release = releases.find(r => r.id === job.id)
    const hash = job.hash
    try {
      await advance(job, release, github, vt, now, checkpoint)
      job.attempts = 0
      job.next = now + 4 * MIN
    } catch (error) {
      // Back off for rate limits, unavailable assets or transient service faults.
      // Log only our own known statuses, never response bodies or signed URLs.
      failure = failureReason(error, job.hash ? 'analysis' : 'asset verification')
      job.attempts++
      job.next = now + Math.min(360, 5 * 2 ** Math.min(job.attempts - 1, 7)) * MIN
    }
    if (hash !== job.hash || job.report) state.dirty = true
    await checkpoint()
  }
  let synced = false
  if (!failure) {
    try {
      synced = await syncReport(state, releases, vt, now)
    } catch (error) {
      failure = failureReason(error, 'report sync')
    }
    if (synced || failure) await checkpoint()
  }
  if (state.dirty) {
    await publish(github, state)
    await checkpoint()
  }
  if (failure) throw new Error('Unlatch scan deferred during ' + failure)
  return job ? (job.report ? 'reported' : 'pending') : synced ? 'synced' : 'idle'
}
