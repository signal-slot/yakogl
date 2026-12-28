#version 300 es
// a highp product of a mediump vector, widened first (dEQP-GLES3 texture.specification, cube)
uniform highp samplerCube u_sampler0;
uniform highp vec4 u_scale;
uniform highp vec4 u_bias;
in mediump vec3 v_coord;
layout(location = 0) out highp vec4 o_color;
void main (void)
{
    o_color = vec4(texture(u_sampler0, v_coord)) * u_scale + u_bias;
}
