import { DurableObject } from 'cloudflare:workers'
import { run } from './scanner.mjs'
import { createGitHub } from './github.mjs'
import { createVT } from './vt.mjs'

export class ReleaseScanner extends DurableObject {
  #running
  async check() {
    // All scheduled invocations share this single persistent queue.
    if (!this.#running) {
      const github = createGitHub(this.env.UNLATCH_TOKEN)
      const vt = createVT(this.env.VT_API_KEY)
      this.#running = run(this.ctx.storage, github, vt)
        .finally(() => { this.#running = undefined })
    }
    return this.#running
  }
}

export default {
  async scheduled(_event, env) {
    const status = await env.SCANNER.getByName('Unlatch').check()
    if (status !== 'idle') console.log('Unlatch release scan', status)
  }
}
