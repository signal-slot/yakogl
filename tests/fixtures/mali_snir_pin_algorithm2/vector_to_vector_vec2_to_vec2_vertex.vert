precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec2 in0;
varying vec2 out0;


void main()
{
    
    out0 = vec2(in0);
    gl_Position = dEQP_Position;

}
