precision mediump float;
precision mediump int;
attribute highp vec4 dEQP_Position;
attribute float in0;
varying float out0;


float func (const in float a)
{
    float b = -a;
    return 2.0 * b;
}

void main()
{
    
    float f = in0;
    float g = func(f);
    out0 = f + g;
    gl_Position = dEQP_Position;

}
