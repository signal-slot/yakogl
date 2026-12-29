precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
#if 1
#    if 0
    out0 = -1.0;
#    else
#        if 0
    out0 = -1.0;
#        elif 1
    out0 = 1.0;
#        else
    out0 = -1.0;
#        endif
#    endif
#endif
    gl_Position = dEQP_Position;

}
