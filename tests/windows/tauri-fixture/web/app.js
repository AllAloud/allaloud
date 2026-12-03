document.getElementById('action').addEventListener('click', () => {
  document.getElementById('status').textContent = 'Application update complete';
  document.title = 'AllAloud Tauri CI updated';
});
