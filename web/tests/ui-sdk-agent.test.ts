import { describe, expect, it, vi } from 'vitest'
import { render, cleanup, fireEvent, waitFor } from '@testing-library/vue'
import { defineComponent, ref } from 'vue'
import { createAgent } from '@ui-sdk/vue/agent'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import FolderPicker from '~/components/FolderPicker.vue'
import { api } from '~/api/client'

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

  it('toggles Disclosure backed by @ui-sdk/vue/collapsible', async () => {
    const open = ref(false)
    const Harness = defineComponent({
      components: { Disclosure },
      setup() {
        return { open }
      },
      template: `
        <Disclosure v-model:open="open" label="More details">
          <p>Hidden details content</p>
        </Disclosure>
      `,
    })

    const { getByRole } = render(Harness, {
      global: { stubs: { UIcon: true } },
    })
    const btn = getByRole('button', { name: 'More details' })
    expect(btn.getAttribute('aria-expanded')).toBe('false')
    await fireEvent.click(btn)
    expect(open.value).toBe(true)
    expect(btn.getAttribute('aria-expanded')).toBe('true')
    cleanup()
  })

  it('renders FolderPicker as an expandable @ui-sdk/vue/tree', async () => {
    const spy = vi.spyOn(api, 'dirs').mockImplementation(async (p = '') => {
      if (!p || p === '/root') {
        return { path: '/root', parent: '/', dirs: ['Courses', 'Notes'], files: 0 }
      }
      if (p === '/root/Courses') {
        return { path: '/root/Courses', parent: '/root', dirs: ['Biology'], files: 0 }
      }
      return { path: p, parent: '/root', dirs: [], files: 0 }
    })

    const picked = ref('')
    const Harness = defineComponent({
      components: { FolderPicker },
      setup() {
        return { picked }
      },
      template: `<FolderPicker start="/root" @change="(p) => (picked = p)" />`,
    })

    const { findByRole } = render(Harness, {
      global: {
        mocks: { $t: (k: string) => k },
        stubs: {
          UButton: { template: '<button><slot /></button>' },
          UInput: { template: '<input />' },
        },
      },
    })

    const tree = await findByRole('tree', { name: 'picker.folders' })
    expect(tree).toBeDefined()
    const item = await findByRole('treeitem', { name: 'Courses' })
    await fireEvent.click(item)
    await waitFor(() => expect(picked.value).toBe('/root/Courses'))
    spy.mockRestore()
    cleanup()
  })
})
