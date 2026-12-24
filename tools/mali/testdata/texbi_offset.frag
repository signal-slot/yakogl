#version 300 es
/* Texel offsets: textureOffset, texelFetchOffset and a 3D textureLodOffset
 * (Bifrost: the offsets packed 8:8:8:8 into one staging word). */
precision highp float;
uniform sampler2D tex;
uniform highp sampler3D vol;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    vec2 uv = v_xy * 0.5 + 0.5;
    vec4 a = textureOffset(tex, uv, ivec2(1, -2));
    vec4 b = texelFetchOffset(tex, ivec2(uv * 32.0), 1, ivec2(-1, 3));
    vec4 c = textureLodOffset(vol, vec3(uv, 0.25), 0.5, ivec3(2, 0, -1));
    fragColor = vec4(a.r, b.g, c.b, a.a);
}
