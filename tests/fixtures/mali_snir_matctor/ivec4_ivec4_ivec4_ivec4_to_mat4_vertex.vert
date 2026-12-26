precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec4 a_in0;
attribute vec4 a_in1;
attribute vec4 a_in2;
attribute vec4 a_in3;
varying mat4 out0;


void main()
{
    ivec4 in0 = ivec4(a_in0);
ivec4 in1 = ivec4(a_in1);
ivec4 in2 = ivec4(a_in2);
ivec4 in3 = ivec4(a_in3);

    out0 = mat4(in0, in1, in2, in3);
    gl_Position = dEQP_Position;

}
