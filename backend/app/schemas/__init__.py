"""Shared schema primitives."""

from __future__ import annotations

from pydantic import BaseModel


class SessionPermissions(BaseModel):
    view: bool = True
    control: bool = False
    file_transfer: bool = False
    clipboard: bool = False
    audio: bool = False

    @classmethod
    def full(cls) -> SessionPermissions:
        return cls(view=True, control=True, file_transfer=True, clipboard=True, audio=False)

    @classmethod
    def view_only(cls) -> SessionPermissions:
        return cls()
