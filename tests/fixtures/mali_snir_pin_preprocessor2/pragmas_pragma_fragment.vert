precision mediump float;
attribute highp vec4 dEQP_Position;

varying float v_val;
void main()
{
    v_val = 1.0;
    gl_Position = dEQP_Position;

}
