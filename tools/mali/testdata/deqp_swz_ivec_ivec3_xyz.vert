precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec3 a_in0;
varying vec3 v_out0;
ivec3 out0;


void main()
{
    ivec3 in0 = ivec3(a_in0);

    out0 = in0.xyz;
    gl_Position = dEQP_Position;
v_out0 = vec3(out0);

}
