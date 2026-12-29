precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec4 a_in0;
varying vec2 out0;


void main()
{
    bvec4 in0 = bvec4(a_in0);

    out0 = vec2(in0);
    gl_Position = dEQP_Position;

}
