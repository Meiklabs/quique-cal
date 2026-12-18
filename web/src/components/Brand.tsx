export function Brand({ hero = false }: { hero?: boolean }) {
  return (
    <span className={hero ? 'brand brand--hero' : 'brand'}>
      <img src={hero ? '/logo.svg' : '/favicon.png'} alt="" />
      Quique
    </span>
  );
}
