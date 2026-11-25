import { useUiStore, type ConfirmRequest } from './ui'

export function confirmDialog(req: ConfirmRequest | string): Promise<boolean> {
  return useUiStore().confirmDialog(req)
}
