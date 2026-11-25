import { describe, expect, it } from 'vitest'
import { render, cleanup } from '@testing-library/vue'
import { defineComponent, ref } from 'vue'
import { createAgent } from '@ui-sdk/vue/agent'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'

describe('Carrel @ui-sdk/vue agent operability', () => {
  it('observes and operates CarrelSegmented by accessible name', async () => {
    const agent = createAgent()
    const picked = ref('screen')

    const Harness = defineComponent({
      components: { CarrelSegmented },
      setup() {
        const items = [
          { value: 'screen', label: 'On screen' },
          { value: 'paper', label: 'On paper' },
        ]
        return { picked, items }
      },
      template: `
        <CarrelSegmented
          v-model="picked"
          :items="items"
          aria-label="Exam mode"
        />
      `,
    })

    render(Harness, {
      global: {
        stubs: { UIcon: true },
      },
    })

    const snap = agent.snapshot()
    const seg = snap.find((c) => c.label === 'Exam mode')
    expect(seg).toBeDefined()
    expect(seg?.value).toBe('screen')

    const res = await agent.act({
      steps: [{ ref: 'Exam mode', action: 'setValue', args: ['paper'] }],
    })
    expect(res.ok).toBe(true)
    expect(picked.value).toBe('paper')
    cleanup()
  })
})
