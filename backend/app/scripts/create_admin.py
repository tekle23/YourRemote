"""Create or promote the bootstrap administrator.

Usage:
    python -m app.scripts.create_admin
"""

from __future__ import annotations

import asyncio

from sqlalchemy import select

from app.core.config import settings
from app.core.security import hash_password
from app.db.session import async_session_maker, init_models
from app.models import User


async def main() -> None:
    await init_models()
    email = settings.admin_email.lower().strip()
    async with async_session_maker() as db:
        result = await db.execute(select(User).where(User.email == email))
        user = result.scalar_one_or_none()
        if user is None:
            user = User(
                email=email,
                password_hash=hash_password(settings.admin_password),
                full_name=settings.admin_name,
                is_superuser=True,
                is_active=True,
            )
            db.add(user)
            print(f"Created administrator {email}")
        else:
            user.is_superuser = True
            user.is_active = True
            print(f"Promoted existing user {email} to administrator")
        await db.commit()


if __name__ == "__main__":
    asyncio.run(main())
