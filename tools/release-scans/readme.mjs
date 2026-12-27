import { REPO } from './assets.mjs'

export const START = '<!-- unlatch:release-scan -->'
export const END = '<!-- /unlatch:release-scan -->'
export const BASELINE = 500036401
export const ORIGINAL = '75b75c828154f2168fc346591377cfb128f679adbbc5e2274899a469127bc001'
const BAR = '<!-- unlatch:scan-history -->'
const link = hash => 'https://www.virustotal.com/gui/file/' + hash + '/detection'
const day = result => new Date(result.date * 1000).toISOString().slice(0, 10)
const flagged = r => r.malicious + r.suspicious
const stats = r => flagged(r) + '/' + r.total + ' flagged'
const color = r => !r ? '64748B' : flagged(r) ? 'B45309' : '047857'
const code = value => '\x60' + value + '\x60'

function badge({ hash, tag, report }) {
  const summary = report ? stats(report) : 'pending'
  const label = encodeURIComponent((tag + ' ' + summary).replaceAll('-', '--').replaceAll('_', '__'))
  const image = 'https://img.shields.io/badge/VirusTotal-' + label + '-' + color(report)
  return '[![VirusTotal for ' + tag + ' (' + summary + ')](' + image +
    '?logo=virustotal&logoColor=white)](' + link(hash) + ')'
}

function finding(result) {
  if (!result) return '> [!NOTE]\n> The VirusTotal scan is pending. No verdict is available yet.'
  const n = flagged(result)
  const detail = '> On ' + day(result) + ' UTC, **' + n + ' of ' + result.total +
    ' reporting engines** flagged this file (' + result.malicious + ' malicious, ' +
    result.suspicious + ' suspicious).'
  if (!n) return detail + ' A scan cannot guarantee safety.'
  const names = result.vendors.slice(0, 12)
    // VirusTotal lists the APEX engine under SecureAge on the public detection tab.
    .map(value => value === 'APEX' ? 'SecureAge' : value)
    .map(value => code(value.replace(/[^A-Za-z0-9 ._()+-]/g, '').slice(0, 55) || 'Unknown'))
  return '> [!WARNING]\n' + detail + '\n>\n> Engines reporting a finding include ' +
    names.join(', ') + '. Keep any antivirus block in place and review the linked report.'
}

function primary(job) {
  return [badge(job), finding(job.report),
    '<details>\n<summary>Verify the ' + job.tag + ' download in PowerShell</summary>',
    'Compare the SHA-256 below with ' + code('Get-FileHash .\\Unlatch.exe -Algorithm SHA256') +
      ' in the download folder. A match confirms file identity only.',
    '\x60\x60\x60text\n' + job.hash + '\n\x60\x60\x60', '</details>'].join('\n\n')
}

// Keep historical results clearly dated and separate from the current stable download.
function history(others, previous) {
  if (!others.length) return ''
  const rows = others.sort((a,b) => b.published - a.published || b.id - a.id).map(j => {
    const name = '[' + j.tag + '](https://github.com/' + REPO + '/releases/tag/' + j.tag + ')' +
      (j.preview ? ' (prerelease)' : '')
    if (j.id === BASELINE && j.hash === ORIGINAL) {
      // A later appeal decision may supersede our one-time baseline lookup.
      const row = previous.split(/\r?\n/).find(line =>
        line.startsWith('| ' + name + ' | ') && line.includes(link(ORIGINAL)))
      return row ?? '| ' + name + ' | — | [View current report](' + link(ORIGINAL) + ') |'
    }
    const result = j.report ? stats(j.report) : 'Pending'
    return '| ' + name + ' | ' + (j.report ? day(j.report) : '—') + ' | [' + result + '](' + link(j.hash) + ') |'
  })
  return '\n\n' + BAR + '\n<details>\n<summary>Other releases and prereleases</summary>\n\n' +
    'These are dated snapshots. Open a report for its current results.\n\n' +
    '| Release | Scan date (UTC) | VirusTotal |\n| --- | --- | --- |\n' + rows.join('\n') +
    '\n\n</details>'
}

export function render(text, jobs, latest, updateBaseline = false) {
  if (text.split(START).length !== 2 || text.split(END).length !== 2 ||
      text.indexOf(START) >= text.indexOf(END)) throw new Error('Missing or ambiguous scan markers')
  const [before,rest] = text.split(START)
  const [content,after] = rest.split(END)
  let main = content.split(BAR)[0].trim()
  const active = jobs.find(j => j.id === latest)
  if (active?.preview) throw new Error('Prerelease cannot replace the stable scan')
  if (active && active.id !== BASELINE) {
    main = primary(active)
  } else if (latest === BASELINE) {
    // The two historical vendor appeals have their own independently maintained warning.
    if (!main.includes(ORIGINAL)) throw new Error('Changed baseline section')
    if (updateBaseline && active?.report) {
      main = main.replace(/^\[!\[VirusTotal[^\n]+/, badge(active))
    }
  } else {
    // Never let the previous hash appear to validate a different latest download.
    main = '> [!WARNING]\n> The latest release has no verified scan yet. Check its release assets before use.'
  }
  const output = main + history(jobs.filter(j => j.id !== latest), content)
  const eol = text.includes('\r\n') ? '\r\n' : '\n'
  return before + START + eol + output.replace(/\r?\n/g, eol) + eol + END + after
}
