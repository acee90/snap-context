<script lang="ts">
  import { onMount } from 'svelte';
  import { Check, ChevronRight } from '@lucide/svelte';
  import { invoke, listen, type Toast } from './api';
  import Thumbnail from './Thumbnail.svelte';
  let shot = $state<Toast | null>(null);
  onMount(() => {
    const sub = listen<Toast>('saved', (e) => {
      shot = e.payload;
    });
    void sub
      .then(() => invoke<Toast | null>('last_toast'))
      .then((v) => {
        if (v) shot = v;
      });
    return () => {
      void sub.then((off) => off());
    };
  });
</script>

<button class="saved-toast" onclick={() => invoke('open_history')} title="최근 캡처 열기">
  {#if shot}<span class="toast-thumb"><Thumbnail id={shot.id} /></span>
    <span class="toast-copy"
      ><strong><Check size={14} /> 캡처 저장됨</strong><small>{shot.name}</small></span
    ><ChevronRight size={16} />
  {/if}
</button>
