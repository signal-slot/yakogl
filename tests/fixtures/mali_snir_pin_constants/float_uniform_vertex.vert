precision highp float;
attribute highp vec4 dEQP_Position;
varying float out0;

uniform float uni0;
void main()
{
    out0 = uni0;
    gl_Position = dEQP_Position;

}
