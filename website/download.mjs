const platforms = {
  'macos-universal': 'macOS · Intel & Apple Silicon',
  'linux-x86_64': 'Linux · x86_64 AppImage',
  'windows-x86_64': 'Windows · x86_64 installer',
};

export function detectPlatform(nav) {
  const platform = (nav.userAgentData?.platform || nav.platform || '').toLowerCase();
  const ua = (nav.userAgent || '').toLowerCase();
  if (/android|iphone|ipad|ipod/.test(ua) || (platform.includes('mac') && nav.maxTouchPoints > 1)) return null;
  if (platform.includes('mac')) return 'macos-universal';
  // UA platform hints alone cannot distinguish x86_64 from ARM Linux/Windows.
  const architecture = nav.userAgentData?.architecture || '';
  if (/arm|aarch/.test(architecture.toLowerCase()) || /aarch64|arm64|armv\d/.test(ua)) return null;
  const x64 = architecture === 'x86' && nav.userAgentData?.bitness === '64' || /x86_64|x64|win64|amd64/.test(ua);
  if (!x64) return null;
  if (platform.includes('linux')) return 'linux-x86_64';
  if (platform.includes('win')) return 'windows-x86_64';
  return null;
}

export function validDownloads(manifest) {
  if (!manifest || !Array.isArray(manifest.downloads)) return [];
  return manifest.downloads.filter(item => {
    if (!platforms[item.platform] || !/^[a-f0-9]{64}$/.test(item.sha256 || '')) return false;
    try { return new URL(item.url).protocol === 'https:'; } catch { return false; }
  });
}

async function init() {
  const button = document.getElementById('download');
  const status = document.getElementById('download-status');
  try {
    const response = await fetch('./releases.json', {cache: 'no-cache'});
    if (!response.ok) throw new Error('Release information unavailable');
    const manifest = await response.json();
    const downloads = validDownloads(manifest);
    let nav = navigator;
    if (navigator.userAgentData?.getHighEntropyValues) {
      try {
        const hints = await navigator.userAgentData.getHighEntropyValues(['architecture','bitness']);
        nav = {platform: navigator.platform, userAgent: navigator.userAgent, maxTouchPoints: navigator.maxTouchPoints,
          userAgentData: {...hints, platform: navigator.userAgentData.platform}};
      } catch { /* Low-entropy platform hints and explicit choices remain available. */ }
    }
    const platform = detectPlatform(nav);
    const match = downloads.find(item => item.platform === platform);
    for (const item of downloads) {
      const row = document.createElement('li');
      const link = document.createElement('a');
      link.href = item.url;
      link.textContent = platforms[item.platform];
      const checksum = document.createElement('small');
      const details = document.createElement('details');
      const summary = document.createElement('summary');
      summary.textContent = 'SHA-256';
      checksum.textContent = item.sha256;
      checksum.style.overflowWrap = 'anywhere';
      details.append(summary,checksum);
      row.append(link,details);
      document.getElementById('downloads').append(row);
    }
    if (match) {
      button.href = match.url;
      button.firstChild.textContent = `Download for ${platform.startsWith('macos') ? 'macOS' : platform.startsWith('windows') ? 'Windows' : 'Linux'} `;
      button.hidden = false;
      status.textContent = platforms[platform];
    } else {
      status.textContent = downloads.length ? 'Choose your platform below.' : 'Packaged downloads will appear here when the first release is published.';
    }
    document.getElementById('release-detail').textContent = downloads.length && manifest.version ? `Batik ${manifest.version}` : '';
  } catch {
    status.textContent = 'Downloads are temporarily unavailable. Please try again later.';
  }
}

if (typeof document !== 'undefined') init();
