# AetherFlow native adapter. Network architecture ported from Dan Racusin's CEP implementation.
def _build_prompt_model(torch, nn, functional, vocabulary_size):
    class PanoConv(nn.Module):
        def __init__(self, input_channels, output_channels):
            super().__init__()
            self.conv = nn.Conv2d(input_channels, output_channels, 3)

        def forward(self, value):
            value = functional.pad(value, (1, 1, 0, 0), mode="circular")
            value = functional.pad(value, (0, 0, 1, 1), mode="reflect")
            return self.conv(value)

    class PromptPanorama(nn.Module):
        output_size = (128, 256)

        def __init__(self):
            super().__init__()
            self.embedding = nn.Embedding(vocabulary_size, 64, padding_idx=0)
            self.condition = nn.Sequential(nn.Linear(64, 128), nn.SiLU(), nn.Linear(128, 96))
            self.seed = nn.Parameter(torch.zeros(1, 48, 8, 16))
            self.seed_condition = nn.Linear(96, 48)
            self.blocks = nn.ModuleList((PanoConv(48, 48), PanoConv(48, 32), PanoConv(32, 24), PanoConv(24, 16)))
            self.film = nn.ModuleList((nn.Linear(96, 96), nn.Linear(96, 64), nn.Linear(96, 48), nn.Linear(96, 32)))
            self.output = PanoConv(16, 3)
            nn.init.normal_(self.seed, mean=0.0, std=0.02)
            nn.init.constant_(self.output.conv.bias, -2.5)

        def forward(self, token_ids):
            mask = token_ids.ne(0).unsqueeze(-1)
            embedded = self.embedding(token_ids)
            pooled = (embedded * mask).sum(dim=1) / mask.sum(dim=1).clamp_min(1)
            condition = self.condition(pooled)
            value = self.seed.expand(token_ids.shape[0], -1, -1, -1)
            value = value + self.seed_condition(condition).unsqueeze(-1).unsqueeze(-1)
            for block, film in zip(self.blocks, self.film):
                value = functional.interpolate(value, scale_factor=2, mode="bilinear", align_corners=False)
                value = block(value)
                scale, bias = film(condition).chunk(2, dim=1)
                value = functional.silu(value * (1.0 + 0.1 * scale.unsqueeze(-1).unsqueeze(-1)) + bias.unsqueeze(-1).unsqueeze(-1))
            return functional.sigmoid(self.output(value))

    return PromptPanorama()
