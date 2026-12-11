<template>
  <details class="port-explainer" data-testid="port-explainer">
    <summary>How the board addresses work</summary>
    <pre>your control software --> http://127.0.0.1:9014/ --> smoothie-bench forwards --> board0 web server (port 80 inside its private network)
                          ws://127.0.0.1:9015/  --> smoothie-bench forwards --> board0 WebSocket (port 80)</pre>
    <p>
      Each board has its own private network inside smoothie-bench; nothing on your network sees it directly. smoothie-bench listens on the
      ports shown here and forwards each connection to the board. Point your control software (for example smoothie-control) at these URLs
      exactly as you would at a real Smoothieboard's address. Two redirects exist because some host software opens the HTTP and WebSocket
      services on separate ports. The firmware sees ordinary connections from 10.0.2.2.
    </p>
  </details>
</template>

<script setup lang="ts">
/** What the port redirects are (spec 07 7.18.4); the ports in the diagram are board0's defaults. */
</script>

<style scoped>
.port-explainer pre { overflow-x: auto; }
</style>
