precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec3 in0;
varying vec3 out0;


void main()
{
    
    out0 = in0.zyx;
    gl_Position = dEQP_Position;

}
