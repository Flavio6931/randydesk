/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        obsidian: {
          canvas: '#0B0D11',
          titlebar: '#0E1117',
          sidebar: '#101319',
          card: '#141821',
          elevated: '#1B202C',
          border: '#1F2533',
          'border-strong': '#2A3347',
          cobalt: '#2F81F7',
          'cobalt-hover': '#3B8CFF',
          emerald: '#10B981',
          amber: '#F59E0B',
          danger: '#EF4444',
        },
      },
      fontFamily: {
        sans: [
          'Inter',
          'Segoe UI Variable',
          'Segoe UI',
          'system-ui',
          '-apple-system',
          'sans-serif',
        ],
        mono: [
          'JetBrains Mono',
          'Cascadia Code',
          'Consolas',
          'ui-monospace',
          'monospace',
        ],
      },
      boxShadow: {
        glass: '0 12px 36px -8px rgba(0, 0, 0, 0.65), 0 0 0 1px rgba(255, 255, 255, 0.04)',
        card: '0 4px 20px -4px rgba(0, 0, 0, 0.45)',
      },
    },
  },
  plugins: [],
};
