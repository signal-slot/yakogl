precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec3 in0;
varying vec3 out0;


void main()
{
    
    out0 = vec3(in0);
    gl_Position = dEQP_Position;

}
