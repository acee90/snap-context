<script lang="ts">
  import { Image as ImageIcon } from '@lucide/svelte';
  import { invoke } from './api';
  let { id, version = '' }: { id: number; version?: string } = $props();
  let url = $state('');
  let host = $state<HTMLSpanElement>();
  $effect(() => {
    const current = id;
    void version;
    if (!host) return;
    let active = true;
    let objectUrl = '';
    url = '';
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        observer.disconnect();
        invoke<ArrayBuffer>('thumbnail', { id: current })
          .then((bytes) => {
            if (!active) return;
            objectUrl = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
            url = objectUrl;
          })
          .catch(() => {});
      },
      { rootMargin: '150px' },
    );
    observer.observe(host);
    return () => {
      observer.disconnect();
      active = false;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  });
</script>

<span class="thumb-content" bind:this={host}
  >{#if url}<img src={url} alt="" draggable="false" />{:else}<ImageIcon
      size={22}
      aria-hidden="true"
    />{/if}</span
>
