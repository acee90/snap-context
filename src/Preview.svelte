<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke, listen, type Capture } from './api';
  import Editor from './Editor.svelte';

  type Request = { items: Capture[]; edit: boolean };
  let current = $state.raw<Request | null>(null);
  let editor = $state<Editor>();

  function open(request: Request | null) {
    if (!request) {
      // A capture shortcut or opening the library can temporarily hide this window.
      if (!editor?.hasChanges()) current = null;
      return;
    }
    if (!current || !editor) {
      current = request;
      return;
    }
    const sameItems = current.items.length === request.items.length &&
      current.items.every((item, i) =>
        item.id === request.items[i].id && item.digest === request.items[i].digest);
    if (sameItems) editor.setEditing(request.edit);
    else editor.requestClose(() => { current = request; });
  }

  onMount(() => {
    let received = false;
    const changed = listen<Request | null>('preview-changed', ({ payload }) => {
      received = true;
      open(payload);
    });
    const close = listen('request-close', () => {
      if (editor) editor.requestClose();
      else void invoke('close_preview');
    });
    void changed.then(() => invoke<Request | null>('current_preview')).then(request => {
      if (!received) open(request);
    });
    return () => {
      received = true;
      for (const sub of [changed, close]) void sub.then(off => off());
    };
  });
</script>

{#if current}
  {#key current}
    <Editor bind:this={editor} items={current.items} edit={current.edit} />
  {/key}
{/if}
