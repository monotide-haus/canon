// happy-dom hosts the React HUD and screens. It has no WebGL, so tests stub
// PixiStage where they mount <App/>, and enemy.test stubs pixi.js's Sprite
// class. The HUD's placement is App.css's: it is added to the document here
// so layout can be read back with getComputedStyle.
import { readFileSync } from 'node:fs';
import { GlobalRegistrator } from '@happy-dom/global-registrator';

GlobalRegistrator.register();

// Vite sets import.meta.env.DEV; bun aliases import.meta.env to process.env.
// App exposes its simulation as window.__sim when it is set.
process.env.DEV = 'true';

const style = document.createElement('style');
style.textContent = readFileSync(new URL('../src/App.css', import.meta.url), 'utf8');
document.head.appendChild(style);
