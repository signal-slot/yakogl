precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec2 a_in0;
attribute vec2 a_in1;
varying mat2 out0;


void main()
{
    bvec2 in0 = bvec2(a_in0);
bvec2 in1 = bvec2(a_in1);

    out0 = mat2(in0, in1);
    gl_Position = dEQP_Position;

}
