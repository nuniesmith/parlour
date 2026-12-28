import { tick } from 'svelte';

/** For the first field of a form that takes the place of the button that opened it: the
 *  field takes the focus, and the button has it back when the form closes (R25-83). */
export function focusFrom(button: () => HTMLElement | null) {
  return (field: HTMLElement) => {
    field.focus();
    return () => void tick().then(() => button()?.focus());
  };
}
