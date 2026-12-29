precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
    #define VAL 4
    #if (VAL > 4)
        out0 = 0.0;
    #else
        out0 = 1.0;
    #endif
    gl_Position = dEQP_Position;

}
