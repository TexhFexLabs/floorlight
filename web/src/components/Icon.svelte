<script lang="ts">
  import { ICONS, type IconName } from '../lib/icons';

  let {
    name,
    size = 16,
    strokeWidth = 1.75,
    class: className = '',
  }: {
    name: IconName;
    size?: number;
    strokeWidth?: number;
    class?: string;
  } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={strokeWidth}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  class={className}
>
  {@html ICONS[name]}
</svg>
