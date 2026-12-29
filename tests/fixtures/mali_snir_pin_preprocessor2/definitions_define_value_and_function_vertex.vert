precision mediump float;
attribute highp vec4 dEQP_Position; varying float out0; 
#    define        VALUE            (1.5 + 2.5)
#    define        FUNCTION(__LINE__, b)    __LINE__+b

void main()
{
    out0 = FUNCTION(VALUE, ((0.2) + 1.8) );
    gl_Position = dEQP_Position;

}
