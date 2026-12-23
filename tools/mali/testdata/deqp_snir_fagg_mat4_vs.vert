precision mediump float;
attribute highp vec4 dEQP_Position;
attribute mat4 in0;
varying mat4 out0;


mat4 func (mat4 a)
{
    return -2.0*a;
}

void main()
{
    
    out0 = func(in0);
    gl_Position = dEQP_Position;

}
