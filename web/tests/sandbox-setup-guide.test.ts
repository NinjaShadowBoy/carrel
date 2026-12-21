import { describe, expect, it } from 'vitest'
import { fireEvent, render } from '@testing-library/vue'
import { defineComponent } from 'vue'
import SandboxSetupGuide from '~/components/sandbox/SandboxSetupGuide.vue'
import TechIcon from '~/components/TechIcon.vue'
import { i18n } from '~/i18n'
import type { SandboxStatus } from '~/api/types'

const stubs = {
  UButton: defineComponent({
    props: ['disabled', 'loading', 'type', 'icon', 'size', 'color', 'variant', 'href', 'target', 'rel'],
    emits: ['click'],
    template:
      '<a v-if="href" :href="href"><slot /></a><button v-else :type="type || \'button\'" :disabled="disabled || loading" @click="$emit(\'click\', $event)"><slot /></button>',
  }),
  UBadge: defineComponent({
    props: ['color', 'variant', 'size'],
    template: '<span class="u-badge"><slot /></span>',
  }),
  UAlert: defineComponent({
    props: ['color', 'icon', 'title', 'description'],
    template: '<div class="u-alert" role="alert"><strong>{{ title }}</strong><span>{{ description }}</span></div>',
  }),
  UIcon: defineComponent({
    props: ['name'],
    template: '<span class="u-icon" :data-icon="name" />',
  }),
  CarrelSegmented: defineComponent({
    props: ['modelValue', 'items'],
    emits: ['update:modelValue'],
    template:
      '<div class="segmented"><button v-for="item in items" :key="item.value" :data-active="item.value === modelValue" @click="$emit(\'update:modelValue\', item.value)">{{ item.label }}</button></div>',
  }),
  CopyButton: defineComponent({
    props: ['text', 'size'],
    template: '<button type="button" class="copy-stub" :data-text="text">Copy</button>',
  }),
  Disclosure: defineComponent({
    props: ['label', 'block'],
    template: '<details><summary>{{ label }}</summary><slot /></details>',
  }),
}

function makeStatus(overrides: Partial<SandboxStatus> = {}): SandboxStatus {
  return {
    available: false,
    runtime: null,
    daemon_running: false,
    cached_presets: [],
    presets: ['python', 'c-gcc'],
    ...overrides,
  }
}

describe('SandboxSetupGuide', () => {
  it('shows warning banner when enabled while unavailable and renders Kiri install guide per OS', async () => {
    const { getByText, emitted } = render(SandboxSetupGuide, {
      props: {
        sandbox: makeStatus({ os: 'linux', reason: 'not_installed' }),
        enabled: true,
        pullingPreset: '',
        rechecking: false,
      },
      global: { plugins: [i18n], stubs },
    })

    expect(getByText('Automatic code testing is on, but no runner is ready')).toBeTruthy()
    expect(getByText('Install a local code runner')).toBeTruthy()
    expect(getByText('curl -fsSL https://runkiri.com/install.sh | bash')).toBeTruthy()
    expect(getByText('sudo apt install podman')).toBeTruthy()

    await fireEvent.click(getByText('macOS'))
    expect(getByText('brew install --cask libracoder/kiri/kiri')).toBeTruthy()
    expect(getByText('brew install podman && podman machine init && podman machine start')).toBeTruthy()

    await fireEvent.click(getByText('Windows'))
    expect(getByText('winget install RedHat.Podman')).toBeTruthy()

    await fireEvent.click(getByText('Recheck'))
    expect(emitted('recheck')).toHaveLength(1)
  })

  it('shows daemon start command and permission error details', () => {
    const stopped = render(SandboxSetupGuide, {
      props: {
        sandbox: makeStatus({
          os: 'linux',
          runtime: 'podman',
          daemon_running: false,
          reason: 'daemon_stopped',
        }),
        enabled: false,
        pullingPreset: '',
        rechecking: false,
      },
      global: { plugins: [i18n], stubs },
    })
    expect(stopped.getByText('Podman is installed, but not running')).toBeTruthy()
    expect(stopped.getByText('systemctl --user start podman.socket')).toBeTruthy()

    const denied = render(SandboxSetupGuide, {
      props: {
        sandbox: makeStatus({
          os: 'linux',
          runtime: 'docker',
          daemon_running: false,
          reason: 'permission_denied',
          error_detail: 'permission denied while trying to connect to /var/run/docker.sock',
        }),
        enabled: false,
        pullingPreset: '',
        rechecking: false,
      },
      global: { plugins: [i18n], stubs },
    })
    expect(denied.getByText('Permission denied for Docker')).toBeTruthy()
    expect(denied.getByText('permission denied while trying to connect to /var/run/docker.sock')).toBeTruthy()
    expect(denied.getByText('sudo usermod -aG docker $USER')).toBeTruthy()
  })

  it('renders tiered preset_details with size, shared-image badge, note, and pull action', async () => {
    const { getByText, emitted } = render(SandboxSetupGuide, {
      props: {
        sandbox: makeStatus({
          available: true,
          runtime: 'kiri',
          context: 'kiri',
          daemon_running: true,
          reason: 'ready',
          cached_presets: ['python'],
          presets: ['python', 'typescript'],
          preset_details: [
            {
              id: 'python',
              label: 'Python',
              image: 'python:3.12-alpine',
              approx_mb: 50,
              tier: 1,
              cached: true,
              memory_mb: 256,
              timeout_secs: 15,
            },
            {
              id: 'typescript',
              label: 'TypeScript',
              image: 'node:22-alpine',
              approx_mb: 45,
              tier: 2,
              cached: false,
              memory_mb: 256,
              timeout_secs: 15,
              shared_with: 'python',
              note: 'Erasable syntax only',
            },
          ],
        }),
        enabled: true,
        pullingPreset: '',
        rechecking: false,
      },
      global: { plugins: [i18n], stubs },
    })

    expect(getByText('Core languages')).toBeTruthy()
    expect(getByText('More languages')).toBeTruthy()
    expect(getByText('~50 MB')).toBeTruthy()
    expect(getByText('Shares image with Python')).toBeTruthy()
    expect(getByText('Erasable syntax only')).toBeTruthy()

    const tsCard = getByText('TypeScript').closest('li')
    const tsBtn = [...(tsCard?.querySelectorAll('button') ?? [])].find((b) => b.textContent?.includes('Download'))
    expect(tsBtn).toBeTruthy()
    await fireEvent.click(tsBtn!)
    expect(emitted('pull')?.[0]).toEqual(['typescript'])
  })
})

describe('TechIcon', () => {
  it('resolves aliases to lazy public/tech SVG URLs and falls back for unknown techs', () => {
    const kiri = render(TechIcon, { props: { tech: 'kiri', size: 18 }, global: { stubs } })
    expect(kiri.container.querySelector('img')?.getAttribute('src')).toBe('./tech/kiri.svg')
    expect(kiri.container.querySelector('img')?.getAttribute('loading')).toBe('lazy')

    const js = render(TechIcon, { props: { tech: 'node' }, global: { stubs } })
    expect(js.container.querySelector('img')?.getAttribute('src')).toBe('./tech/javascript.svg')

    const unknown = render(TechIcon, { props: { tech: 'fortran' }, global: { stubs } })
    expect(unknown.container.querySelector('img')).toBeNull()
    expect(unknown.container.querySelector('[data-icon="i-lucide-code-2"]')).toBeTruthy()
  })
})
