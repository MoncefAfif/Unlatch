import test from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { run } from './scanner.mjs'
import { START, END, BASELINE, ORIGINAL, render } from './readme.mjs'

const now = Date.parse('2027-01-02T00:05:00Z')
const tick = 300000
const root = 'https://github.com/MoncefAfif/Unlatch/releases/'
const digest = value => createHash('sha256').update(value).digest('hex')
const template = ['Unrelated header', START, '[![VirusTotal old badge](url)](old)',
  'Original warning ' + ORIGINAL, END, 'Unrelated footer'].join('\n')
function fixture() {
  const files = new Map()
  function release(id, tag, preview = false) {
    const exe = Buffer.from('test fixture ' + tag)
    function asset(name, bytes) {
      const url = root + 'download/' + tag + '/' + name
      files.set(url, bytes)
      return { name, digest:'sha256:' + digest(bytes), size:bytes.length, state:'uploaded',
        browser_download_url:url }
    }
    return { id, tag_name:tag, html_url:root+'tag/'+tag, draft:false, prerelease:preview,
      published_at:'2027-01-02T00:00:00Z', assets:[asset('Unlatch.exe',exe),
        asset('SHA256SUMS.txt',Buffer.from(digest(exe)+'  Unlatch.exe\n'))] }
  }
  let saved
  const storage = { get:async () => structuredClone(saved),
    put:async (_,v) => { saved = structuredClone(v) } }
  const stable = release(8, 'v0.5.0')
  const releases = [stable]
  const hash = stable.assets[0].digest.slice(7)
  const github = {
    text:template, writes:0, latest:stable,
    assertPublic:async () => {},
    fetch:async url => {
      if (url.endsWith('/latest')) return Response.json(github.latest)
      if (url.endsWith('page=1')) return Response.json(releases)
      assert.ok(files.has(url))
      return new Response(files.get(url))
    },
    read:async () => ({ text:github.text, sha:'current' }),
    write:async (sha,text) => { assert.equal(sha,'current'); github.text=text; github.writes++ },
  }
  const report = { hash, date:now/1000, total:70, malicious:1, suspicious:1,
    vendors:['A','B'] }
  const vt = {
    uploads:0, report:null, state:'pending',
    lookup:async () => vt.report,
    upload:async bytes => { assert.equal(digest(bytes),hash); vt.uploads++; return 'example-id' },
    poll:async (id,h) => { assert.equal(id,'example-id'); assert.equal(h,hash); return vt.state },
  }
  return { stable, releases, release, report, files, github, vt, hash,
    check:(i=0) => run(storage,github,vt,now+i*tick) }
}

test('a manual sync uses the verified hash once and accepts later detections too', async () => {
  const f = fixture()
  f.vt.report = f.report
  await f.check()
  let reads = 0
  f.vt.lookup = async hash => { assert.equal(hash, f.hash); reads++; return f.vt.report }
  f.stable.body = '<!-- unlatch:sync-scan ' + ORIGINAL + ' 1 -->'
  assert.equal(await f.check(1), 'idle')
  f.stable.body = 'Release notes\r\n<!-- unlatch:sync-scan ' + f.hash + ' 1 -->\r\n'
  f.vt.report = { ...f.report, date:f.report.date + 60, total:63, malicious:0, suspicious:0, vendors:[] }
  assert.equal(await f.check(2), 'synced')
  assert.match(f.github.text, /0\/63 flagged/)
  assert.doesNotMatch(f.github.text, /!WARNING/)
  assert.equal(await f.check(3), 'idle')
  assert.equal(reads, 1)
  f.stable.body = '<!-- unlatch:sync-scan ' + f.hash + ' 2 -->'
  f.vt.report = { ...f.report, date:f.report.date + 120 }
  await f.check(4)
  assert.match(f.github.text, /2 of 70 reporting engines/)
  assert.equal(reads, 2)
  assert.equal(f.vt.uploads, 0)
})

test('a stable handover checks the old file and keeps the refreshed row in later publications', async () => {
  const f = fixture()
  f.vt.report = f.report
  await f.check()
  let previousReads = 0
  f.vt.lookup = async hash => {
    if (hash !== f.hash) return { ...f.report, hash }
    previousReads++
    return { ...f.report, date:f.report.date + 30, total:63, malicious:0, suspicious:0, vendors:[] }
  }
  f.github.latest = f.release(9, 'v0.6.0')
  f.releases.unshift(f.github.latest)
  await f.check(1)
  f.releases.push(f.release(10, 'v0.7.0-rc.1', true))
  await f.check(2)
  const [main, history] = f.github.text.split('<!-- unlatch:scan-history -->')
  assert.match(main, /v0\.6\.0 \(2\/70 flagged\)/)
  assert.match(history, /v0\.5\.0.*0\/63 flagged/)
  assert.equal(previousReads, 1)
  assert.equal(f.vt.uploads, 0)
})

test('older, unchanged or invalid manual reports cannot clear the existing warning', async () => {
  for (const kind of ['older', 'same', 'empty', 'different', 'unavailable', 'future']) {
    const f = fixture()
    f.vt.report = f.report
    await f.check()
    const original = f.github.text
    f.stable.body = '<!-- unlatch:sync-scan ' + f.hash + ' 1 -->'
    const fresh = { ...f.report, date:f.report.date + 60, malicious:0, suspicious:0, vendors:[] }
    f.vt.report = {
      older:{ ...fresh, date:f.report.date - 1 }, same:{ ...fresh, date:f.report.date },
      empty:{ ...fresh, total:0 }, different:{ ...fresh, hash:ORIGINAL },
      unavailable:null, future:{ ...fresh, date:f.report.date + 3600 },
    }[kind]
    if (['older','same'].includes(kind)) await f.check(1)
    else await assert.rejects(f.check(1), /deferred/)
    assert.equal(f.github.text, original)
    assert.equal(f.vt.uploads, 0)
    assert.equal(await f.check(2), 'idle')
  }
})

test('a transient sync failure retries with backoff, a write conflict reuses the new result', async () => {
  const f = fixture()
  f.vt.report = f.report
  await f.check()
  f.stable.body = '<!-- unlatch:sync-scan ' + f.hash + ' 1 -->'
  f.vt.lookup = async () => { throw new Error('VirusTotal returned HTTP 429') }
  await assert.rejects(f.check(1), /429/)
  assert.equal(await f.check(2), 'idle')
  const write = f.github.write
  f.vt.lookup = async () => ({ ...f.report, date:f.report.date + 60, total:72 })
  f.github.write = async () => { throw new Error('conflict') }
  await assert.rejects(f.check(3), /conflict/)
  f.github.write = write
  f.vt.lookup = async () => assert.fail('duplicate lookup')
  await f.check(4)
  assert.match(f.github.text, /2 of 72 reporting engines/)
})

test('publish pending then verified counts, never re-upload on an idle tick', async () => {
  const f=fixture()
  assert.equal(await f.check(),'pending')
  assert.match(f.github.text,/pending/)
  assert.ok(f.github.text.includes(f.hash))
  assert.ok(!f.github.text.includes(ORIGINAL))
  assert.equal(await f.check(1),'pending')
  assert.equal(f.github.writes,1)
  f.vt.state='complete'
  f.vt.report=f.report
  assert.equal(await f.check(2),'reported')
  assert.match(f.github.text,/2 of 70 reporting engines/)
  assert.match(f.github.text,/1 malicious, 1 suspicious/)
  assert.match(f.github.text,/^Unrelated header/)
  assert.match(f.github.text,/Unrelated footer$/)
  assert.equal(await f.check(3),'idle')
  assert.equal(f.github.writes,2)
  assert.equal(f.vt.uploads,1)
})

test('a broken poll can recover only from an independently verified fresh file report', async () => {
  const f = fixture()
  await f.check()
  f.vt.poll = async () => { throw new Error('VirusTotal analysis identity mismatch') }
  f.vt.report = f.report
  assert.equal(await f.check(1), 'reported')
  assert.match(f.github.text, /2 of 70/)
  assert.equal(await f.check(2), 'idle')
  assert.equal(f.vt.uploads, 1)
})

test('poll recovery rejects missing, mismatched, pre-submission and unchanged results', async () => {
  for (const mode of ['missing', 'wrong hash', 'old', 'unchanged']) {
    const f = fixture()
    if (mode === 'unchanged') {
      f.vt.report = {...f.report, date:f.report.date - 86400}
      f.vt.reanalyze = async () => 'example-id'
    }
    await f.check()
    f.vt.poll = async () => { throw new Error('private data') }
    if (mode === 'wrong hash') f.vt.report = {...f.report, hash:ORIGINAL}
    if (mode === 'old') f.vt.report = {...f.report, date:f.report.date - 120}
    await assert.rejects(f.check(1), { message:'Unlatch scan deferred during analysis' })
    assert.match(f.github.text, /pending/)
    assert.equal(f.github.writes, 1)
  }
})

test('a rate-limited poll does not make a second request', async () => {
  const f = fixture()
  await f.check()
  f.vt.poll = async () => { throw new Error('VirusTotal returned HTTP 429') }
  f.vt.lookup = async () => assert.fail('unexpected second request')
  await assert.rejects(f.check(1), /HTTP 429/)
  assert.match(f.github.text, /pending/)
})

test('the README labels the APEX engine as SecureAge without changing the verified counts', async () => {
  const f = fixture()
  f.vt.report = {...f.report, suspicious:0, vendors:['APEX']}
  assert.equal(await f.check(), 'reported')
  assert.match(f.github.text, /1 of 70 reporting engines/)
  assert.match(f.github.text, /include `SecureAge`/)
  assert.doesNotMatch(f.github.text, /APEX/)
  assert.deepEqual(f.vt.report.vendors, ['APEX'])
})

test('a bad checksum blocks uploads and removes stale verification text', async () => {
  const f=fixture()
  const url=f.stable.assets[1].browser_download_url
  f.files.set(url,Buffer.alloc(f.files.get(url).length))
  await assert.rejects(f.check(),/deferred/)
  assert.equal(f.vt.uploads,0)
  assert.ok(!f.github.text.includes(ORIGINAL))
  assert.match(f.github.text,/no verified scan/)
})

test('retry a README conflict without resubmission and preserve intervening edits', async () => {
  const f=fixture()
  const write=f.github.write
  f.github.write=async () => { throw new Error('conflict') }
  f.vt.report={...f.report,malicious:0,suspicious:0,vendors:[]}
  await assert.rejects(f.check(),/conflict/)
  f.vt.lookup=async () => assert.fail('duplicate scan')
  f.github.write=write
  f.github.text+='\nnew footer'
  await f.check(1)
  assert.match(f.github.text,/VirusTotal for v0\.5\.0 \(0\/70 flagged\).*\/detection\)\n\n<details>/)
  assert.doesNotMatch(f.github.text,/0 of 70 reporting engines|cannot guarantee safety/)
  assert.match(f.github.text,/new footer$/)
  assert.equal(f.vt.uploads,0)
})

test('prereleases get a history row without replacing the stable result', async () => {
  const f=fixture()
  const preview=f.release(9,'v0.6.0-rc.1',true)
  f.releases.push(preview)
  f.vt.lookup=async hash => ({...f.report,hash})
  await f.check()
  await f.check(1)
  const [main,history]=f.github.text.split('<!-- unlatch:scan-history -->')
  assert.match(main,/Verify the v0.5.0/)
  assert.ok(!main.includes('v0.6.0'))
  assert.match(history,/v0.6.0-rc.1/)
  assert.ok(history.includes(preview.assets[0].digest.slice(7)))
})

test('reuse an existing hash by requesting a new analysis if it predates release', async () => {
  const f=fixture()
  f.vt.report={...f.report,date:f.report.date-86400}
  let count=0
  f.vt.reanalyze=async h => { assert.equal(h,f.hash); count++; return 'example-id' }
  await f.check()
  assert.match(f.github.text,/pending/)
  f.vt.state='complete'
  await f.check(1)
  assert.match(f.github.text,/pending/)
  f.vt.report=f.report
  await f.check(2)
  assert.match(f.github.text,/2 of 70/)
  assert.equal(count,1)
  assert.equal(f.vt.uploads,0)
})

test('incomplete, rate-limited or mismatched data never becomes a zero-detection badge', async () => {
  const f=fixture()
  f.vt.lookup=async () => { throw new Error('429') }
  await assert.rejects(f.check(),/deferred/)
  f.vt.lookup=async () => ({...f.report,hash:ORIGINAL})
  await assert.rejects(f.check(1),/deferred/)
  assert.match(f.github.text,/pending/)
  assert.doesNotMatch(f.github.text,/0 of/)
  assert.equal(f.vt.uploads,0)
})

test('an unexpected change of the latest release blocks the write', async () => {
  const f=fixture()
  f.vt.lookup=async () => {
    f.github.latest=f.release(19,'v0.6.0')
    return f.report
  }
  await assert.rejects(f.check(),/changed before publication/)
  assert.equal(f.github.writes,0)
})

test('baseline scan keeps the case history and a later manual clearance intact', () => {
  const job={id:BASELINE,tag:'v0.4.1',hash:ORIGINAL,report:fixture().report}
  const first=render(template,[job],BASELINE,true)
  assert.match(first,/Original warning/)
  assert.match(first,/2%2F70/)
  const cleared=first.replace('Original warning','Updated by reviewer')
  assert.equal(render(cleared,[job],BASELINE),cleared)
  for (const text of [template+START,template+END,'no markers']) {
    assert.throws(()=>render(text,[job],BASELINE),/scan markers/)
  }
})

test('a follow-up decision on the original release survives later publications', () => {
  const baseline = { id:BASELINE, tag:'v0.4.1', hash:ORIGINAL, report:fixture().report }
  const current = { id:8, tag:'v0.5.0', hash:fixture().hash, report:fixture().report }
  const published = render(template, [baseline,current], 8)
  assert.match(published, /View current report/)
  const edited = published.replace('View current report', 'Updated after review')
  assert.equal(render(edited, [baseline,current], 8), edited)
})

test('a lost upload response is reconciled by hash before another submission', async () => {
  const f = fixture()
  f.vt.upload = async () => { f.vt.uploads++; throw new Error('timeout') }
  await assert.rejects(f.check(), /deferred/)
  assert.equal(await f.check(1), 'pending')
  f.vt.report = f.report
  assert.equal(await f.check(2), 'reported')
  assert.equal(f.vt.uploads, 1)
})
