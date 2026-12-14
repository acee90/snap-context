<script lang="ts">
  import History from './History.svelte';
  import Overlay from './Overlay.svelte';
  import Saved from './Saved.svelte';
  import Editor from './Editor.svelte';
  const view = new URLSearchParams(location.search).get('view');
</script>

{#if view === 'capture'}<Overlay />{:else if view === 'toast'}<Saved />{:else if view === 'editor'}<Editor />{:else}<History />{/if}
