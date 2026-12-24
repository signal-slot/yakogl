#version 300 es
/* A signed 3D texture at an explicit and at the computed LOD (Bifrost: the
 * S32 format, the Z coordinate's staging word). One sampler, as
 * texbi_shadow_arr. */
precision highp float;
precision highp int;
uniform highp isampler3D vol;
uniform float zz;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    vec3 p = vec3(v_xy * 0.5 + 0.5, zz);
    ivec4 b = textureLod(vol, p, 1.5);
    ivec4 c = texture(vol, p);
    fragColor = vec4(vec2(b.zw + c.xy) / 127.0, 0.0, 1.0);
}
