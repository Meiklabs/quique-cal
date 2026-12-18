const INTEGRATIONS = [
  {
    id: 'google-calendar',
    name: 'Google Calendar',
    description: 'Sincroniza las reservas confirmadas con tu calendario de Google.',
    icon: (
      <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <rect x="2" y="3" width="12" height="11" rx="2" />
        <path d="M5 1.5v3M11 1.5v3M2 6.5h12" />
      </svg>
    ),
  },
  {
    id: 'microsoft-365',
    name: 'Microsoft 365',
    description: 'Sincroniza las reservas confirmadas con tu calendario de Microsoft 365.',
    icon: (
      <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <rect x="2" y="2" width="5" height="5" rx="1" />
        <rect x="9" y="2" width="5" height="5" rx="1" />
        <rect x="2" y="9" width="5" height="5" rx="1" />
        <rect x="9" y="9" width="5" height="5" rx="1" />
      </svg>
    ),
  },
];

export function IntegrationsPage() {
  return (
    <div>
      <div className="page-head">
        <h1>Integraciones</h1>
      </div>
      <p className="muted small">Conecta tus calendarios para sincronizar las reservas confirmadas.</p>
      <div className="integration-list">
        {INTEGRATIONS.map((integration) => (
          <article key={integration.id} className="card integration-item">
            <span className="integration-icon">{integration.icon}</span>
            <div className="integration-body">
              <h2>{integration.name}</h2>
              <p className="muted small">{integration.description}</p>
            </div>
            <div className="integration-actions">
              <span className="badge muted-badge">No conectada</span>
              <button type="button" className="btn secondary small" disabled title="Próximamente">
                Conectar
              </button>
            </div>
          </article>
        ))}
      </div>
    </div>
  );
}
