// Note specification says that returned value is undefined if no return
// statement has been executed. In this case func() is called only with
// positive values.
precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float in0;
varying float out0;


float func (float f)
{
    if (f > 0.0)
        return -f;
}

void main ()
{
    
    out0 = func(in0);
    gl_Position = dEQP_Position;

}
