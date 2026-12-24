precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec4 in0;
attribute vec4 in1;
attribute vec4 in2;
attribute vec4 in3;
varying mat4 out0;


void main()
{
    
    out0 = mat4(in0, in1, in2, in3);
    gl_Position = dEQP_Position;

}
