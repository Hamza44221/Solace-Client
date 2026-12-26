import { UserRound } from 'lucide-react';
import { useState } from 'react';

export function AccountAvatar({ size, uuid, refreshKey, uploadedAvatar }: {
  size: 32 | 40;
  uuid?: string;
  refreshKey?: number;
  uploadedAvatar?: string;
}) {
  const [failedUrl, setFailedUrl] = useState<string>();
  const [initialTime] = useState(Date.now);
  const avatarUrl = uuid ? `https://mc-heads.net/avatar/${encodeURIComponent(uuid)}/64?t=${refreshKey ?? initialTime}` : undefined;

  return (
    <span className={`${size === 32 ? 'size-8' : 'size-10'} grid shrink-0 place-items-center overflow-hidden rounded-md border border-ink/10 bg-window text-secondary`}>
      {avatarUrl && failedUrl !== avatarUrl && (
        <img
          src={avatarUrl}
          width={size}
          height={size}
          alt=""
          className={`col-start-1 row-start-1 size-full object-cover ${uploadedAvatar ? 'opacity-0' : ''}`}
          onError={() => setFailedUrl(avatarUrl)}
        />
      )}
      {uploadedAvatar ? (
        <img src={uploadedAvatar} width={size} height={size} alt="" className="col-start-1 row-start-1 size-full [image-rendering:pixelated]" />
      ) : (!avatarUrl || failedUrl === avatarUrl) && <UserRound size={size / 2} aria-hidden="true" />}
    </span>
  );
}
