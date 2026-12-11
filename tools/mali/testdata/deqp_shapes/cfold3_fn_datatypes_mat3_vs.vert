precision mediump float;
attribute highp vec4 dEQP_Position;
attribute mat3 in0;
varying mat3 out0;


mat3 func (mat3 a)
{
    return -2.0*a;
}

void main()
{
    
    out0 = func(in0);
    gl_Position = dEQP_Position;

}
