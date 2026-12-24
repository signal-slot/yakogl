#version 300 es
/* textureGrad on a 2D and a 3D texture: the gradient descriptor
 * (Bifrost: a GRDESC_DER look-up whose first word is the LOD word). */
precision highp float;
uniform sampler2D tex;
uniform highp sampler3D vol;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    vec2 uv = v_xy * 0.5 + 0.5;
    vec4 a = textureGrad(tex, uv, vec2(0.01, 0.0), vec2(0.0, 0.02));
    vec4 b = textureGrad(vol, vec3(uv, 0.5), vec3(0.01, 0.0, 0.0), vec3(0.0, 0.02, 0.03));
    fragColor = vec4(a.rg, b.ba);
}
