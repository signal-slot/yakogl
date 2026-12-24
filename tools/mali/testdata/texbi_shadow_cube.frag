#version 300 es
/* A depth comparison of a cube map (Bifrost: the cube descriptor and the
 * comparator). One sampler, as texbi_shadow_arr. */
precision mediump float;
uniform mediump samplerCubeShadow cube;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    float c = texture(cube, vec4(v_xy, 1.0, 0.25));
    fragColor = vec4(c, c, c, 1.0);
}
