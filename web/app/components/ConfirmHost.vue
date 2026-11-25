<script setup lang="ts">
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from '@ui-sdk/vue/alert-dialog'
import { uiConfirm, type ConfirmRequest } from '~/stores/ui'

const TypedContent = AlertDialogContent<ConfirmRequest>
</script>

<template>
  <AlertDialog :controller="uiConfirm.controller">
    <AlertDialogBackdrop class="confirm-backdrop" />
    <TypedContent v-slot="{ state }" class="confirm-dialog">
      <div class="confirm-body">
        <AlertDialogTitle class="confirm-title">{{ state.payload?.title ?? '' }}</AlertDialogTitle>
        <AlertDialogDescription v-if="state.payload?.description" class="confirm-desc">
          {{ state.payload.description }}
        </AlertDialogDescription>
      </div>
      <div class="confirm-actions">
        <AlertDialogClose class="confirm-btn cancel">
          {{ state.payload?.cancelLabel ?? $t('common.cancel') }}
        </AlertDialogClose>
        <AlertDialogClose
          value="confirm"
          class="confirm-btn primary"
          :class="{ danger: state.payload?.danger }"
          :data-agent-confirm="state.payload?.danger ? '' : undefined"
        >
          {{ state.payload?.confirmLabel ?? $t('common.continue') }}
        </AlertDialogClose>
      </div>
    </TypedContent>
  </AlertDialog>
</template>

<style scoped>
.confirm-backdrop {
  position: fixed;
  inset: 0;
  z-index: 980;
  background: var(--scrim);
}
.confirm-dialog {
  position: fixed;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  z-index: 990;
  width: min(440px, calc(100vw - 24px));
  padding: 20px;
  border-radius: 12px;
  border: 1px solid var(--rule-strong);
  background: var(--surface);
  color: var(--ink);
  box-shadow: var(--shadow-pop);
  display: grid;
  gap: 18px;
}
.confirm-body { display: grid; gap: 8px; }
.confirm-title { margin: 0; font: 600 1rem/1.35 var(--sans); color: var(--ink); }
.confirm-desc { margin: 0; font: 400 var(--fs-sm)/1.5 var(--sans); color: var(--muted); }
.confirm-actions { display: flex; justify-content: flex-end; gap: 8px; flex-wrap: wrap; }
.confirm-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 34px;
  padding: 6px 14px;
  border-radius: 8px;
  font: 500 var(--fs-sm)/1 var(--sans);
  cursor: pointer;
  border: 1px solid var(--rule-strong);
  background: var(--surface);
  color: var(--ink);
  transition: background-color var(--t-fast), border-color var(--t-fast);
}
.confirm-btn.cancel:hover { background: var(--surface-2); }
.confirm-btn.primary {
  border-color: var(--primary);
  background: var(--primary);
  color: var(--primary-ink);
}
.confirm-btn.primary.danger {
  border-color: var(--bad);
  background: var(--bad);
  color: #ffffff;
}
</style>
