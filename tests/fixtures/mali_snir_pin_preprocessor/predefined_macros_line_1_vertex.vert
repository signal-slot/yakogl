const mediump int line = __LINE__;
precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
    out0 = float(line);
    gl_Position = dEQP_Position;

}
