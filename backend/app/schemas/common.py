"""Small shared response schemas."""

from __future__ import annotations

from pydantic import BaseModel, Field


class Pagination(BaseModel):
    total: int = Field(ge=0)
    limit: int = Field(ge=1)
    offset: int = Field(ge=0)


class MessageResponse(BaseModel):
    message: str
