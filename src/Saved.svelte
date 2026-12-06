<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { invoke, listen, type Toast } from './api';

  let shot = $state<Toast | null>(null);
  let preview = $state('');

  onMount(() => {
    let newest = 0;
    let mounted = true;
    let currentUrl = '';

    async function display(info: Toast | null) {
      if (!info || info.id <= newest || !mounted) return;
      newest = info.id;
      let url = '';
      try {
        const bytes = await invoke<ArrayBuffer>('thumbnail', { id: info.id });
        url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
        const image = new Image();
        image.src = url;
        await image.decode();
      } catch {
        URL.revokeObjectURL(url);
        url = '';
      }
      if (!mounted || newest !== info.id) {
        URL.revokeObjectURL(url);
        return;
      }
      URL.revokeObjectURL(currentUrl);
      currentUrl = url;
      preview = url;
      shot = info;
      await tick();
      await invoke('present_toast', { id: info.id });
    }

    const listener = listen<Toast>('saved', e => void display(e.payload));
    void listener.then(() => invoke<Toast | null>('last_toast')).then(display);
    return () => {
      mounted = false;
      URL.revokeObjectURL(currentUrl);
      void listener.then(off => off());
    };
  });
</script>

{#if shot}
  <button
    class="saved-toast"
    aria-label={shot.name + ' 저장됨. 최근 캡처 열기'}
    onclick={() => invoke('open_history')}
  >
    {#if preview}
      <img src={preview} alt="" draggable="false" />
      <span class="toast-caption">{shot.name}</span>
    {:else}
      <span class="toast-fallback">캡처 저장됨</span>
    {/if}
  </button>
{/if}
