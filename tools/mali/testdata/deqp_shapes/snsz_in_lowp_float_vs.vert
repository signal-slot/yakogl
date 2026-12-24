precision mediump float;
precision mediump int;
attribute highp vec4 dEQP_Position;
attribute float in0;
varying float out0;


float func (in lowp float a)
{
    a = -a;
    return 2.0 * a;
}

void main()
{
    
    float f = in0;
    float g = func(f);
    out0 = f + g;
    gl_Position = dEQP_Position;

}
