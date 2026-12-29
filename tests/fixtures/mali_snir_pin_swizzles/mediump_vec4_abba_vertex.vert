precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec4 in0;
varying vec4 out0;


void main()
{
    
    out0 = in0.abba;
    gl_Position = dEQP_Position;

}
