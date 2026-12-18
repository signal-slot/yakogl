precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec2 a_in0;
varying vec2 v_out0;
ivec2 out0;


void main()
{
    ivec2 in0 = ivec2(a_in0);

    out0 = in0.xy;
    gl_Position = dEQP_Position;
v_out0 = vec2(out0);

}
