precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec2 in0;
attribute vec2 in1;
varying mat2 out0;


void main()
{
    
    out0 = mat2(in0, in1);
    gl_Position = dEQP_Position;

}
