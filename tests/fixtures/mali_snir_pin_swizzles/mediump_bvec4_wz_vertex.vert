precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec4 a_in0;
varying vec2 v_out0;
bvec2 out0;


void main()
{
    bvec4 in0 = bvec4(a_in0);

    out0 = in0.wz;
    gl_Position = dEQP_Position;
v_out0 = vec2(out0);

}
