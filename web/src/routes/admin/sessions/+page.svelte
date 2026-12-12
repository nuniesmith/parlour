<script lang="ts">
  // Server → Sessions: who is playing what right now (UI3 cards), what
  // each finished video playback measured (T24), and every profile's
  // listening sessions (AB8).
  import ListeningHistory from '$lib/ListeningHistory.svelte';
  import NowPlaying from '$lib/NowPlaying.svelte';
  import PlaybackQuality from '$lib/PlaybackQuality.svelte';
</script>

<NowPlaying />
<PlaybackQuality />
<ListeningHistory />
